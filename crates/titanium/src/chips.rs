//! `ChipSearchField`: a search box whose committed filter tokens show as chips before the caret (AP-BRW-16, 17,
//! 25). The app owns the query language: it parses what the user types, decides when text becomes a chip, and
//! passes the chips back in. The field only draws them and reports what was done to them.

use std::rc::Rc;

use crate::chrome_button::Size;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, Focusable as _, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};

use crate::textbox::TextBox;
use crate::field::TextInput;
use crate::icon::Icon;
use crate::theme::{Palette, Theme};
use crate::tokens::{Radius, Text, Width};

/// One committed filter token: what the chip shows, and the accessible name of its ✕.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    label: SharedString,
    remove_label: SharedString,
}

impl Chip {
    /// `label` is what the chip says (`type: weapon`); `remove_label` names its ✕ for accessibility and as its
    /// tooltip ("Remove type:weapon", with the token as the user wrote it).
    pub fn new(label: impl Into<SharedString>, remove_label: impl Into<SharedString>) -> Self {
        Chip { label: label.into(), remove_label: remove_label.into() }
    }
}

/// What the user did in the field besides typing (typing arrives as the [`TextInput`]'s own events).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipEvent {
    /// A chip's ✕, or Backspace with the caret at the very start of the text (which removes the last chip).
    /// The index is into the chips the app passed.
    Remove(usize),
    /// Esc with something to clear. The field has already emptied its text; the app drops its chips and filters.
    /// With nothing in the field Esc is left alone, to close whatever is open.
    Clear,
    /// Down arrow: the app moves focus out of the field, into the results.
    FocusOut,
}

type ChipHandler = Rc<dyn Fn(ChipEvent, &mut Window, &mut App)>;

/// A search box with filter chips.
///
/// Keys: Backspace at the start of the text removes the last chip, Esc clears (text first, then the app's
/// chips), Down hands focus to the results. The chips' ✕ buttons are mouse and assistive-technology targets only,
/// so the field stays one tab stop. When the chips outgrow the row they wrap onto further lines.
///
/// # Use when
/// A search with a query language whose parts the user should see and remove one by one (Apex's Explorer).
/// # Don't use when
/// Plain text filtering: use `SearchField`.
/// # Example
/// ```ignore
/// ChipSearchField::new("search", "Search assets", &input, vec![Chip::new("type: weapon", "Remove type:weapon")])
///     .trailing(MenuButton::new("filters", "Filters", entries).icon(Icon::Filter))
///     .on_event(|event, window, cx| …)
/// ```
#[derive(IntoElement)]
pub struct ChipSearchField {
    id: SharedString,
    label: SharedString,
    state: Entity<TextInput>,
    chips: Vec<Chip>,
    placeholder: Option<SharedString>,
    trailing: Option<AnyElement>,
    width: Option<f32>,
    on_event: Option<ChipHandler>,
}

impl ChipSearchField {
    /// `label` names the box for accessibility ("Search assets").
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, state: &Entity<TextInput>, chips: Vec<Chip>) -> Self {
        ChipSearchField {
            id: id.into(),
            label: label.into(),
            state: state.clone(),
            chips,
            placeholder: None,
            trailing: None,
            width: None,
            on_event: None,
        }
    }
    /// Shown while the text is empty and no chip is present (once there are chips it would only read as noise
    /// after them).
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = Some(text.into());
        self
    }
    /// The element at the end of the box: the filter menu's `MenuButton`.
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }
    /// A fixed width from the `Width` scale. Without it the field fills its row.
    pub fn width(mut self, width: Width) -> Self {
        self.width = Some(width.px());
        self
    }
    pub fn on_event(mut self, handler: impl Fn(ChipEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_event = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ChipSearchField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let chip_total = self.chips.len();
        let has_chips = chip_total > 0;
        if let Some(text) = self.placeholder {
            let wanted = if has_chips { SharedString::default() } else { text };
            let shown = window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-placeholder", self.id))), cx, |_, _| None::<SharedString>);
            if shown.read(cx).as_ref() != Some(&wanted) {
                shown.update(cx, |s, _| *s = Some(wanted.clone()));
                self.state.update(cx, |s, cx| s.set_placeholder(wanted, window, cx));
            }
        }
        let focused = self.state.read(cx).focus_handle(cx).contains_focused(window, cx);
        let handler = self.on_event;
        let emit = move |event: ChipEvent, window: &mut Window, cx: &mut App| {
            if let Some(h) = &handler {
                h(event, window, cx);
            }
        };

        let (wash, pressed) = (crate::primitives::neutral_wash(cx), crate::button::pressed_fill(&p, Theme::get(cx).id.is_dark()).hsla());
        let chips = self.chips.into_iter().enumerate().map(|(i, chip)| chip_view(i, chip, &p, wash, emit.clone()));

        let state_for_keys = self.state.clone();
        let key_emit = emit.clone();
        let state_for_focus = self.state.clone();
        let has_text = !self.state.read(cx).value().is_empty();
        let clear = (has_chips || has_text).then(|| {
            let state = self.state.clone();
            let emit = emit.clone();
            let hover = p.hover;
            div()
                .id("chip-search-clear")
                .role(Role::Button)
                .aria_label("Clear search")
                .test_support()
                .flex_none()
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(Radius::Xs.px())
                .cursor_pointer()
                .text_color(p.muted.hsla())
                .hover(move |s| s.bg(hover.hsla()).text_color(p.fg.hsla())).active(move |s| s.bg(pressed))
                .tooltip(|window, cx| crate::tooltip::view("Clear search (Esc)", window, cx))
                .child(Icon::Close.xsmall())
                // The press must not reach the box, which would put the caret back in the text.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    state.update(cx, |s, cx| s.replace_all("", window, cx));
                    emit(ChipEvent::Clear, window, cx);
                })
        });
        let wrap = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(4.))
            .gap_y(px(2.))
            .child(div().flex_none().text_color(p.subtle.hsla()).child(Icon::Search.small()))
            .children(chips)
            .child(
                div().flex_1().min_w(px(96.)).child(
                    TextBox::new(&self.state).with_size(Size::Small).appearance(false).aria_label(self.label.clone()).px(px(2.)),
                ),
            );

        let mut el = div()
            .id(ElementId::from(self.id))
            .role(Role::Search)
            .aria_label(self.label)
            .test_support()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(4.))
            .min_h(px(28.))
            .py(px(1.))
            .pl(px(8.))
            .pr(px(2.))
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(if focused { p.accent.hsla() } else { p.border_strong.hsla() })
            .bg(p.raised.hsla())
            .text_size(Text::Body.metrics().0)
            .text_color(p.fg.hsla())
            .cursor_text()
            // A press anywhere in the box (the gaps between chips, its padding) puts the caret in the text.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                state_for_focus.update(cx, |s, cx| s.focus(window, cx));
            })
            // Captured, so these run before the text input's own handling of the same keys.
            .capture_key_down(move |event, window, cx| handle_key(event, &state_for_keys, chip_total, &key_emit, window, cx))
            .child(wrap)
            .children(clear);
        if let Some(width) = self.width {
            el = el.w(px(width));
        } else {
            el = el.w_full();
        }
        el.children(self.trailing.map(|t| {
            // The button's press is its own: it must not also put the caret in the text.
            div().flex_none().h(px(24.)).flex().items_center().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(t)
        }))
    }
}

/// One chip: its label and its ✕. A borderless pill in the neutral fill, as `Badge` is, so it reads as a token the
/// field holds rather than a box inside a box; `wash` is what its ✕ takes under the pointer.
fn chip_view<F: Fn(ChipEvent, &mut Window, &mut App) + 'static>(i: usize, chip: Chip, p: &Palette, wash: gpui_kit::Hsla, emit: F) -> impl IntoElement + use<F> {
    let fg = p.fg;
    let (size, line, _, face) = Text::MonoSmall.metrics();
    let remove = chip.remove_label;
    let (prefix, value) = split_prefix(&chip.label);
    div()
        .id(("chip", i))
        .role(Role::Group)
        .aria_label(chip.label.clone())
        .test_support()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(2.))
        .h(px(20.))
        .pl(px(6.))
        .pr(px(2.))
        .rounded(Radius::Xs.px())
        .bg(p.hover.hsla())
        .text_size(size)
        .line_height(line)
        .font_family(face.family())
        .text_color(p.fg.hsla())
        // A filter's prefix (`gdt:`) in the accent, so the chip reads as a filter rather than typed text.
        .children(prefix.map(|prefix| div().text_color(p.accent.hsla()).child(prefix)))
        .child(value)
        .child(
            div()
                .id(("chip-remove", i))
                .role(Role::Button)
                .aria_label(remove.clone())
                .test_support()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .rounded(Radius::Xs.px())
                .cursor_pointer()
                .text_color(p.muted.hsla())
                .hover(move |s| s.bg(wash).text_color(fg.hsla()))
                .tooltip(move |window, cx| crate::tooltip::view(remove.clone(), window, cx))
                .child(Icon::Close.xsmall())
                // The press must not reach the box, which would focus the text.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    emit(ChipEvent::Remove(i), window, cx);
                }),
        )
}

/// Backspace at the start, Esc and Down. Captured by the box, so they run before the text input's own handling.
fn handle_key(
    event: &KeyDownEvent,
    state: &Entity<TextInput>,
    chips: usize,
    emit: &impl Fn(ChipEvent, &mut Window, &mut App),
    window: &mut Window,
    cx: &mut App,
) {
    let k = &event.keystroke;
    if k.modifiers.modified() {
        return;
    }
    let (at_start, text_empty) = {
        let s = state.read(cx);
        (s.cursor() == 0 && s.selected_range().is_empty(), s.value().is_empty())
    };
    match k.key.as_str() {
        "backspace" if at_start && chips > 0 => {
            cx.stop_propagation();
            emit(ChipEvent::Remove(chips - 1), window, cx);
        }
        "escape" if !text_empty || chips > 0 => {
            cx.stop_propagation();
            if !text_empty {
                state.update(cx, |s, cx| s.replace_all("", window, cx));
            }
            emit(ChipEvent::Clear, window, cx);
        }
        "down" => {
            cx.stop_propagation();
            emit(ChipEvent::FocusOut, window, cx);
        }
        _ => {}
    }
}

/// `gdt: anov94` or `gdt:anov94` → (`gdt:`, `anov94`); a label without a word-then-colon prefix is all value.
fn split_prefix(label: &SharedString) -> (Option<SharedString>, SharedString) {
    match label.find(':') {
        Some(at) if at > 0 && label[..at].chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
            (Some(SharedString::from(label[..=at].to_owned())), SharedString::from(label[at + 1..].trim_start().to_owned()))
        }
        _ => (None, label.clone()),
    }
}

#[cfg(test)]
mod prefix_tests {
    use super::*;

    #[test]
    fn a_filter_label_splits_into_prefix_and_value() {
        assert_eq!(split_prefix(&"gdt: anov94".into()), (Some("gdt:".into()), "anov94".into()));
        assert_eq!(split_prefix(&"type:xanim".into()), (Some("type:".into()), "xanim".into()));
        assert_eq!(split_prefix(&"plain".into()), (None, "plain".into()));
        assert_eq!(split_prefix(&":odd".into()), (None, ":odd".into()));
        assert_eq!(split_prefix(&"a b: c".into()), (None, "a b: c".into()));
    }
}
