//! A suggestion list hung from a text box that keeps the keyboard: the box holds the caret and moves the highlight,
//! and a press on a row completes it without taking the caret out of the box.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, deferred, div, px,
};

use crate::controls::Kbd;
use crate::elevation::{Elevate as _, Elevation};
use crate::primitives::{hstack, text};
use crate::theme::{Fg, Intent, Theme};
use crate::tokens::{Space, Text};

/// One row: a completion and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestEntry {
    /// What Tab or a click puts in the box (mono).
    pub label: SharedString,
    /// What the completion is ("asset type", "field of xmodel").
    pub detail: SharedString,
    /// How many things it would match, when that's known.
    pub count: Option<usize>,
    /// A filter prefix (`type:`) rather than a value: drawn in the accent colour.
    pub prefix: bool,
}

/// Where the popup sits against the box it hangs from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SuggestAnchor {
    /// Under the box's bottom edge, as wide as the box. Floats over everything.
    Below,
    /// Beside the box: `left` px from its parent's left edge, `width` px wide, its top at the parent's top. Drawn
    /// above a dialog's own layer, which would otherwise cover it.
    Beside { left: f32, width: f32 },
}

type PickHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Suggestions for what is being typed in a text box, under it or beside it, over what is behind.
///
/// The box keeps the keyboard throughout: its owner moves `selected` on ↑↓, completes on Tab and closes on Esc (the
/// footer says so). Place the box and the popup with [`hang`], so the popup is positioned against the box.
///
/// # Use when
/// A search or query box offers completions as you type and must keep its caret (the Explorer's search).
/// # Don't use when
/// A field picks one value from a list: use `SuggestField` or `ChoiceField`, which own their input and list.
/// # Example
/// ```ignore
/// let popup = SuggestPopup::new("search-suggestions", "Fields")
///     .entries(entries)
///     .selected(self.selected)
///     .more(hidden)
///     .on_pick(move |i, window, cx| complete(i, window, cx));
/// hang(SearchField::new(&self.search), Some(popup))
/// ```
#[derive(IntoElement)]
pub struct SuggestPopup {
    id: ElementId,
    heading: SharedString,
    entries: Vec<SuggestEntry>,
    selected: usize,
    more: usize,
    anchor: SuggestAnchor,
    on_pick: Option<PickHandler>,
}

impl SuggestPopup {
    pub fn new(id: impl Into<ElementId>, heading: impl Into<SharedString>) -> Self {
        SuggestPopup {
            id: id.into(),
            heading: heading.into(),
            entries: Vec::new(),
            selected: 0,
            more: 0,
            anchor: SuggestAnchor::Below,
            on_pick: None,
        }
    }
    pub fn entries(mut self, entries: impl IntoIterator<Item = SuggestEntry>) -> Self {
        self.entries = entries.into_iter().collect();
        self
    }
    /// The highlighted row: Tab completes it.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }
    /// How many matches the list leaves out: "12 more. Keep typing to narrow them."
    pub fn more(mut self, count: usize) -> Self {
        self.more = count;
        self
    }
    pub fn anchor(mut self, anchor: SuggestAnchor) -> Self {
        self.anchor = anchor;
        self
    }
    /// A row was pressed: complete it. The press doesn't take the caret out of the box.
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

/// A text box with its suggestion popup, which is placed against the box, so the two share a parent.
pub fn hang(field: impl IntoElement, popup: Option<impl IntoElement>) -> AnyElement {
    div().relative().child(field).children(popup).into_any_element()
}

impl RenderOnce for SuggestPopup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let SuggestPopup { id, heading, entries, selected, more, anchor, on_pick } = self;
        let rows = entries.iter().enumerate().map(|(i, entry)| row(i, entry, i == selected, on_pick.clone(), cx));
        let more = (more > 0).then(|| {
            hstack()
                .pad_x(Space::S2)
                .child(text(Text::Caption, format!("{} more. Keep typing to narrow them.", group_thousands(more))).fg(Fg::Subtle))
        });
        let hints = hstack()
            .pad_x(Space::S2)
            .pad_y(Space::S1)
            .gap(Space::S3)
            .child(text(Text::Micro, "↑↓ choose").fg(Fg::Subtle))
            .child(text(Text::Micro, "Tab complete").fg(Fg::Subtle))
            .child(text(Text::Micro, "Esc close").fg(Fg::Subtle));
        // The popover plane; the lines sit in from its rim so a highlight never meets the rounded corners.
        let list = div()
            .id(id)
            .flex()
            .flex_col()
            .p(px(crate::props::popup::INSET))
            .elevated(Elevation::Popover, cx)
            .child(hstack().pad_x(Space::S2).pad_y(Space::S1).child(text(Text::Micro, heading).fg(Fg::Subtle)))
            .children(rows)
            .children(more)
            .child(hints);
        let place = div().absolute().left_0().occlude();
        match anchor {
            SuggestAnchor::Below => deferred(place.right_0().top_full().mt(px(2.)).child(list)).into_any_element(),
            SuggestAnchor::Beside { left, width } => {
                deferred(place.left(px(left)).w(px(width)).top_0().child(list)).with_priority(1_000_000).into_any_element()
            }
        }
    }
}

fn row(index: usize, entry: &SuggestEntry, selected: bool, pick: Option<PickHandler>, cx: &App) -> AnyElement {
    let p = Theme::get(cx).palette;
    let label = text(Text::MonoSmall, entry.label.clone());
    let label = if entry.prefix { label.intent(Intent::Accent) } else { label };
    let hover = p.hover.hsla();
    let mut row = div()
        .id(("search-suggestion", index))
        .role(Role::ListItem)
        .aria_label(format!("{} {}", entry.label, entry.detail))
        .aria_selected(selected)
        .test_support()
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(26.))
        .px(px(8.))
        .rounded(crate::props::popup::row_radius())
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        // The press must not take the caret out of the box.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().flex_none().child(label))
        .child(hstack().grow().child(text(Text::Caption, entry.detail.clone()).fg(Fg::Subtle).truncate()))
        .children(entry.count.map(|n| text(Text::Caption, group_thousands(n)).fg(Fg::Subtle)))
        .children(selected.then(|| Kbd::new("Tab")));
    if let Some(pick) = pick {
        row = row.on_click(move |_, window, cx| {
            cx.stop_propagation();
            pick(index, window, cx);
        });
    }
    // The highlight is a fill only, as a menu's is: a bar on its edge would push the row's text along.
    if selected {
        row = row.bg(p.accent.with_alpha(0.15).hsla());
    }
    row.into_any_element()
}

/// 1234567 → "1,234,567".
fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Under a box and beside one, with a highlighted row, a filter prefix, a long name and the "more" line.
pub fn stories() -> crate::story::Stories {
    use crate::field::{SearchField, TextInput};
    use crate::story::Story;

    fn entries() -> Vec<SuggestEntry> {
        let entry = |label: &str, detail: &str, count: Option<usize>, prefix: bool| SuggestEntry {
            label: label.to_string().into(),
            detail: detail.to_string().into(),
            count,
            prefix,
        };
        vec![
            entry("type:", "filter by asset type", None, true),
            entry("xmodel", "asset type", Some(18_402), false),
            entry("xanim", "asset type", Some(9_311), false),
            entry("weapon_mp_ar_standard_damage_with_a_long_name", "asset in ar.gdt", Some(1), false),
        ]
    }

    vec![
        Story {
            name: "suggest-popup/below",
            render: |window, cx| {
                let search = window.use_keyed_state("suggest-search", cx, |window, cx| TextInput::new(window, cx).default_value("x"));
                let popup = SuggestPopup::new("search-suggestions", "Asset types").entries(entries()).selected(1).more(1_204);
                div().w(px(420.)).h(px(260.)).child(hang(SearchField::new(&search), Some(popup))).into_any_element()
            },
        },
        Story {
            name: "suggest-popup/beside",
            render: |window, cx| {
                let search = window.use_keyed_state("suggest-beside", cx, |window, cx| TextInput::new(window, cx).default_value("type:"));
                let popup = SuggestPopup::new("beside-suggestions", "Filters")
                    .entries(entries().into_iter().take(2))
                    .anchor(SuggestAnchor::Beside { left: 300., width: 380. });
                div()
                    .w(px(700.))
                    .h(px(160.))
                    .child(hang(div().w(px(280.)).child(SearchField::new(&search)), Some(popup)))
                    .into_any_element()
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::group_thousands;

    #[test]
    fn groups_thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1_204), "1,204");
        assert_eq!(group_thousands(18_402_117), "18,402,117");
    }
}
