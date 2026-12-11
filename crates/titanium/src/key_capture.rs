//! `KeyCapture`: a field that takes the next key the user presses (a shortcut), with a right-click "Clear Shortcut".

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, Keystroke, KeystrokeEvent, ParentElement as _, Render,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use crate::menu::MenuEntry;
use crate::menu_view::ContextMenuExt as _;
use crate::textbox::WellExt as _;
use crate::theme::Theme;
use crate::tokens::Text;

/// What a [`KeyCapture`] tells the app. It never changes its own value: the app checks the shortcut and calls [`KeyCapture::set_value`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyCaptureEvent {
    /// A key was pressed while the field had the keyboard: the keystroke in GPUI's binding form (`ctrl-shift-h`, modifiers in the order ctrl, alt,
    /// shift, platform).
    Captured(SharedString),
    /// "Clear Shortcut" from the field's right-click menu.
    Cleared,
}

/// The keys that are only modifiers: pressing one alone waits for the key it modifies.
const MODIFIER_KEYS: [&str; 6] = ["shift", "control", "alt", "platform", "function", "capslock"];

/// A keystroke in GPUI's binding form, `None` for a modifier pressed alone. Tab and Shift+Tab are not taken (they move the keyboard on).
pub fn binding_text(k: &Keystroke) -> Option<String> {
    if MODIFIER_KEYS.contains(&k.key.as_str()) || k.key.is_empty() {
        return None;
    }
    if k.key == "tab" && !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
        return None;
    }
    let mut out = String::new();
    for (on, name) in [(k.modifiers.control, "ctrl"), (k.modifiers.alt, "alt"), (k.modifiers.shift, "shift"), (k.modifiers.platform, "platform")] {
        if on {
            out.push_str(name);
            out.push('-');
        }
    }
    out.push_str(&k.key);
    Some(out)
}

/// A shortcut field (Qt's `QKeySequenceEdit`): it shows the shortcut as the app spells it; with the keyboard on it, the next key pressed (with its
/// modifiers) is captured instead of running whatever it is bound to, and the right-click menu has "Clear Shortcut", enabled while a shortcut is set.
///
/// # Use when
/// The user binds a key to something (a key-bindings table, a shortcut preference).
/// # Don't use when
/// Typing text: use `TextField`.
pub struct KeyCapture {
    label: SharedString,
    value: SharedString,
    focus: FocusHandle,
    _intercept: Subscription,
}

impl EventEmitter<KeyCaptureEvent> for KeyCapture {}

impl Focusable for KeyCapture {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl KeyCapture {
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let me = cx.entity().downgrade();
        let watched = focus.clone();
        // Interceptors run before any binding is matched, so a captured key never runs its command.
        let intercept = cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
            if !watched.is_focused(window) {
                return;
            }
            let Some(text) = binding_text(&event.keystroke) else { return };
            cx.stop_propagation();
            me.update(cx, |_, cx| cx.emit(KeyCaptureEvent::Captured(text.into()))).ok();
        });
        KeyCapture { label: label.into(), value: value.into(), focus, _intercept: intercept }
    }

    /// The shortcut shown (the app's spelling, `Ctrl+Shift+H`); empty for none.
    pub fn set_value(&mut self, value: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.value = value.into();
        cx.notify();
    }

    pub fn value(&self) -> &SharedString {
        &self.value
    }
}

impl Render for KeyCapture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let focused = self.focus.is_focused(window);
        let shown: SharedString = match (self.value.is_empty(), focused) {
            (true, true) => "Press a key".into(),
            (true, false) => "No shortcut".into(),
            (false, _) => self.value.clone(),
        };
        let (size, line, _, face) = Text::Mono.metrics();
        let me = cx.entity().downgrade();
        let clear = MenuEntry::item("Clear Shortcut", move |_, cx| {
            me.update(cx, |_, cx| cx.emit(KeyCaptureEvent::Cleared)).ok();
        })
        .disabled((self.value.is_empty()).then_some("No shortcut is set"));
        let focus = self.focus.clone();
        div()
            .id(self.label.clone())
            .role(Role::TextInput)
            .aria_label(self.label.clone())
            .track_focus(&self.focus)
            .w_full()
            .h(crate::props::field_height())
            .flex()
            .items_center()
            .px(px(8.))
            // A well like any field: what it captures is typed in, not clicked.
            .well(crate::textbox::Well { ghost: false, ring: focused, live: true, dim: false }, cx)
            .when(focused, |d| d.border_color(p.accent.hsla()))
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(if self.value.is_empty() { p.subtle.hsla() } else { p.fg.hsla() })
            .cursor_text()
            .on_click(move |_, window, cx| focus.focus(window, cx))
            .child(shown)
            .context_menu(Rc::new(vec![clear]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keystroke_becomes_its_binding_text_and_a_lone_modifier_or_tab_does_not() {
        let k = |s: &'static str| Keystroke::parse(s).unwrap();
        assert_eq!(binding_text(&k("ctrl-shift-h")).as_deref(), Some("ctrl-shift-h"));
        assert_eq!(binding_text(&k("alt-f4")).as_deref(), Some("alt-f4"));
        assert_eq!(binding_text(&k("escape")).as_deref(), Some("escape"));
        assert_eq!(binding_text(&k("shift")), None);
        assert_eq!(binding_text(&k("tab")), None);
        assert_eq!(binding_text(&k("ctrl-tab")).as_deref(), Some("ctrl-tab"));
    }
}
