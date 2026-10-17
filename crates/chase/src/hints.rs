//! What the semantic tree can't read from GPUI, noted by the app (or by Titanium) as it draws.
//!
//! GPUI's accessibility data has no "disabled" for a plain element, GPUI Kit's menu items carry no check mark, and a
//! tooltip is a view the overlay owns. Components that know these things say so here (through `titanium`'s
//! `test-support` feature, or directly), and the probe folds them into the tree:
//! - [`set_by_id`] / [`set_by_label`]: `checked` and `disabled` on the node with that element id (its last path
//!   segment) or, for menu items, that label;
//! - [`tooltip_shown`] / [`tooltip_gone`]: the text of the tooltip that is up, reported as `Node::tooltip` on the
//!   element under the pointer and by the `tooltip` request.
//!
//! Everything is thread-local (GPUI draws on one thread) and costs nothing unless a component calls it.

use std::cell::RefCell;
use std::collections::HashMap;

/// What a component says about its node. `None` leaves the node's own state alone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hint {
    pub checked: Option<bool>,
    pub disabled: Option<bool>,
}

#[derive(Default)]
struct Store {
    by_id: HashMap<String, Hint>,
    by_label: HashMap<String, Hint>,
    tooltip: Option<(u64, String)>,
    /// The tooltip view drew since `begin_frame_check`.
    seen: bool,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
}

/// Notes the state of the element whose id is `id` (matched against the last segment of a node's path).
pub fn set_by_id(id: &str, hint: Hint) {
    STORE.with(|s| {
        s.borrow_mut().by_id.insert(id.to_string(), hint);
    });
}

/// Notes the state of the menu item labelled `label` (as its node's accessible name reads).
pub fn set_by_label(label: &str, hint: Hint) {
    STORE.with(|s| {
        s.borrow_mut().by_label.insert(label.to_string(), hint);
    });
}

/// Forgets every note made by label: a menu being built starts from none, so a closed menu's items don't linger.
pub fn clear_labels() {
    STORE.with(|s| s.borrow_mut().by_label.clear());
}

/// What was noted for a node with this last path segment, role and label. A menu item is looked up by label, anything
/// else by id; an id note wins where both exist.
pub fn lookup(last_segment: &str, role: Option<&str>, label: Option<&str>) -> Hint {
    STORE.with(|s| {
        let s = s.borrow();
        let by_id = s.by_id.get(last_segment).copied();
        let by_label = if role.is_some_and(|r| r.eq_ignore_ascii_case("menuitem")) {
            label.and_then(|l| s.by_label.get(l).copied())
        } else {
            None
        };
        match (by_id, by_label) {
            (Some(a), Some(b)) => Hint { checked: a.checked.or(b.checked), disabled: a.disabled.or(b.disabled) },
            (Some(h), None) | (None, Some(h)) => h,
            (None, None) => Hint::default(),
        }
    })
}

/// A tooltip with this `token` (any number unique to the view) is up with `text`.
pub fn tooltip_shown(token: u64, text: &str) {
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        s.tooltip = Some((token, text.to_string()));
        s.seen = true;
    });
}

/// The tooltip with this `token` went away. A newer tooltip that already replaced it stays.
pub fn tooltip_gone(token: u64) {
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        if s.tooltip.as_ref().is_some_and(|(t, _)| *t == token) {
            s.tooltip = None;
        }
    });
}

/// Starts asking whether the tooltip is still up: a hidden tooltip's view can outlive its overlay, but only a tooltip
/// that is showing draws. Call this, let two frames draw, then [`expire_unseen`].
pub fn begin_frame_check() {
    STORE.with(|s| s.borrow_mut().seen = false);
}

/// Forgets the tooltip when it did not draw since [`begin_frame_check`].
pub fn expire_unseen() {
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.seen {
            s.tooltip = None;
        }
    });
}

/// The text of the tooltip that is up, if any.
pub fn tooltip() -> Option<String> {
    STORE.with(|s| s.borrow().tooltip.as_ref().map(|(_, text)| text.clone()))
}

/// A token for [`tooltip_shown`] that no other view has.
pub fn next_token() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_items_are_found_by_label_and_the_rest_by_id() {
        set_by_label("Night", Hint { checked: Some(true), disabled: None });
        set_by_id("preview-lock", Hint { checked: None, disabled: Some(true) });
        assert_eq!(lookup("night", Some("MenuItem"), Some("Night")).checked, Some(true));
        assert_eq!(lookup("night", Some("Button"), Some("Night")), Hint::default(), "a label note is for menu items only");
        assert_eq!(lookup("preview-lock", Some("Button"), None).disabled, Some(true));
        clear_labels();
        assert_eq!(lookup("night", Some("MenuItem"), Some("Night")), Hint::default());
    }

    #[test]
    fn a_newer_tooltip_survives_the_older_one_going() {
        let (a, b) = (next_token(), next_token());
        tooltip_shown(a, "first");
        tooltip_shown(b, "second");
        tooltip_gone(a);
        assert_eq!(tooltip().as_deref(), Some("second"));
        tooltip_gone(b);
        assert_eq!(tooltip(), None);
        // A view that stopped drawing without being dropped.
        tooltip_shown(a, "stale");
        begin_frame_check();
        expire_unseen();
        assert_eq!(tooltip(), None);
        tooltip_shown(a, "live");
        begin_frame_check();
        tooltip_shown(a, "live");
        expire_unseen();
        assert_eq!(tooltip().as_deref(), Some("live"));
    }
}
