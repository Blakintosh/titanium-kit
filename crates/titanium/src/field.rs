//! Text entry: `TextField` and `SearchField` over GPUI Kit's input (IME, selection, undo come with it).
//! Apps hold the state as `Entity<TextInput>` and subscribe to `TextInputEvent`.

pub use gpui_kit::base::input::{InputEvent as TextInputEvent, InputState as TextInput};
use gpui_kit::{
    AnyElement, App, Entity, Focusable as _, InteractiveElement as _, IntoElement, MouseButton, ParentElement, RenderOnce, SharedString, Styled,
    Window, div, px,
};

use crate::textbox::TextBox;
use crate::controls::Kbd;
use crate::icon::Icon;
use crate::theme::Theme;

/// Creates a text input state with a placeholder.
pub fn text_input(placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut gpui_kit::Context<TextInput>) -> TextInput {
    TextInput::new(window, cx).placeholder(placeholder)
}

/// The whole box is the field: a press on its padding, icon or shortcut hint puts the caret in the text. Kit focuses
/// only its frame there, which draws the focus ring while typing goes nowhere.
fn whole_box_focuses(state: &Entity<TextInput>, input: impl IntoElement) -> gpui_kit::Div {
    let state = state.clone();
    div().cursor_text().child(input).on_mouse_down(MouseButton::Left, move |_, window, cx| {
        let focus = state.read(cx).focus_handle(cx);
        if !focus.is_focused(window) {
            focus.focus(window, cx);
        }
    })
}

/// A single-line text field, or selectable read-only text in any type style.
///
/// # Use when
/// Free text in forms and dialogs; or text the user should be able to select and copy, such as an asset's name in
/// its header (`.selectable().style(Text::Title)`).
/// # Don't use when
/// Filtering a list or log: use [`SearchField`], which brings the debounce, clear and count conventions. Text nobody
/// copies: use `text(..)`, which costs no input state.
/// # Example
/// ```ignore
/// TextField::new(&self.name).selectable().style(Text::Title).fg(Fg::Default).accessible_name("Asset name")
/// ```
#[derive(IntoElement)]
pub struct TextField {
    state: Entity<TextInput>,
    mono: bool,
    locked: bool,
    selectable: bool,
    quiet: bool,
    dimmed: bool,
    name: Option<SharedString>,
    style: Option<crate::tokens::Text>,
    fg: Option<crate::theme::Fg>,
    trailing: Option<AnyElement>,
}

impl TextField {
    pub fn new(state: &Entity<TextInput>) -> Self {
        TextField { state: state.clone(), mono: false, locked: false, selectable: false, quiet: false, dimmed: false, name: None, style: None, fg: None, trailing: None }
    }
    /// Ghost at rest inside a `PropertyRow`: no box until the pointer enters the row or the field takes focus.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
    /// Quietens an inactive but editable field (such as a switched-off filter row) until it takes keyboard focus.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
    /// A slot inside the field's right edge, behind a hairline and flush with its height and corners, so a picker's
    /// button (a chevron `FlyoutButton`) reads as part of the field, one combo box, instead of a button beside it.
    /// A press on it never puts the caret in the text, and it stays its own tab stop.
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }
    /// The type style: its size, line height, weight and face, in a box one line (plus 6 px for the selection) high.
    pub fn style(mut self, style: crate::tokens::Text) -> Self {
        self.style = Some(style);
        self
    }
    /// The text's colour (selectable text in a header, `Fg::Muted` for its breadcrumb).
    pub fn fg(mut self, fg: crate::theme::Fg) -> Self {
        self.fg = Some(fg);
        self
    }
    /// The accessible name: what the box is for ("Display Name"), since the box holds only its value.
    /// `Field::input` gives it the field's label.
    pub fn accessible_name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// Text the user can select and copy but not change, drawn as plain text (a read-only value in a details pane).
    pub fn selectable(mut self) -> Self {
        self.selectable = true;
        self
    }
    /// Inputs lock while their dialog's work runs (`DialogSpec::busy`); the dialog says why.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut input = TextBox::new(&self.state).disabled(self.locked).ghost(self.quiet && !self.selectable);
        if let Some(trailing) = self.trailing
            && !self.selectable
        {
            input = input.trailing(trailing);
        }
        if let Some(name) = self.name {
            input = input.aria_label(name);
        }
        if self.selectable {
            // Plain text: no field's inset, so it lines up with the text around it.
            input = input.readonly(true).appearance(false).px_0();
        }
        if self.mono {
            input = input.font_family(crate::tokens::Text::Mono.family());
        }
        if let Some(style) = self.style {
            let (size, line, weight, face) = style.metrics();
            input = input.h(line + px(6.)).text_size(size).line_height(line).font_weight(weight).font_family(face.family());
        }
        if let Some(fg) = self.fg {
            input = input.text_color(Theme::get(cx).palette.fg(fg).hsla());
        }
        if self.locked || self.selectable {
            return div().child(input);
        }
        let focused = self.state.read(cx).focus_handle(cx).is_focused(window);
        let wrap = whole_box_focuses(&self.state, input);
        if self.dimmed && !focused { wrap.opacity(0.62) } else { wrap }
    }
}

/// A search box: magnifier, clear button, and an optional shortcut hint ("Ctrl F").
#[derive(IntoElement)]
pub struct SearchField {
    state: Entity<TextInput>,
    shortcut: Option<SharedString>,
    width: Option<f32>,
    clear_on_escape: bool,
    trailing: Option<AnyElement>,
}

impl SearchField {
    pub fn new(state: &Entity<TextInput>) -> Self {
        SearchField { state: state.clone(), shortcut: None, width: None, clear_on_escape: false, trailing: None }
    }
    /// A slot inside the box's right edge, behind a hairline (a scope or options button), as [`TextField::trailing`].
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }
    /// Escape clears the text, as in any Windows search box (BB-WIN-14). Once it's empty, Escape goes on to close
    /// whatever is open. Off when the app gives Escape a wider meaning here (the log's find also resets filters).
    pub fn clear_on_escape(mut self) -> Self {
        self.clear_on_escape = true;
        self
    }
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }
    /// A width worked out from the room there is (a filter that narrows with its pane).
    pub fn width_px(mut self, px: f32) -> Self {
        self.width = Some(px);
        self
    }
    /// A fixed width in px from the `Width` scale (`FieldMedium` = 260).
    pub fn width(mut self, width: crate::tokens::Width) -> Self {
        self.width = Some(width.px());
        self
    }
}

impl RenderOnce for SearchField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let empty = self.state.read(cx).value().is_empty();
        if self.clear_on_escape {
            self.state.update(cx, |s, _| s.set_clean_on_escape(!empty));
        }
        let p = &Theme::get(cx).palette;
        let mut input = TextBox::new(&self.state)
            .prefix(div().text_color(p.subtle.hsla()).child(Icon::Search.small()))
            .cleanable(true);
        if empty && let Some(keys) = self.shortcut {
            input = input.suffix(Kbd::chord(keys));
        }
        if let Some(trailing) = self.trailing {
            input = input.trailing(trailing);
        }
        let mut wrap = div().flex_none();
        if let Some(w) = self.width {
            wrap = wrap.w(px(w));
        }
        wrap.child(whole_box_focuses(&self.state, input))
    }
}
