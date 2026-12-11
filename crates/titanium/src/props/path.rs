//! `PathField`: a file path in a GDT, shown as it reads and edited as it is stored.

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window, div, px,
};

use crate::textbox::TextBox;
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::Theme;
use crate::tokens::Text;

/// The Browse button's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Browse {
    /// Ready: the tooltip says where it opens ("Choose a file in model_export").
    Ready(SharedString),
    /// Can't be used, and why ("Browsing needs the BO3 install.").
    Disabled(SharedString),
}

/// What a [`PathField`] asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathEvent {
    /// The user typed a path and left the field (or pressed Enter): the text as typed.
    Commit(SharedString),
    /// The Browse button was pressed.
    Browse,
}

/// A path as it reads: a GDT stores every separator doubled (`tbd\\s2\\car.xmod`), which says nothing to the person
/// looking at it. Display only; the stored value is never changed.
pub fn collapse_separators(raw: &str) -> String {
    raw.replace("\\\\", "\\")
}

/// `text` shortened from the front to `fit` characters, led by an ellipsis: the end of a path is the part that tells
/// files apart.
pub fn trim_front(text: &str, fit: usize) -> String {
    let count = text.chars().count();
    if count <= fit || fit < 2 {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(count - (fit - 1)).collect();
    format!("…{tail}")
}

/// A file path with a Browse button. Unfocused it shows the path with doubled backslashes collapsed and, when it
/// doesn't fit, a leading ellipsis (the full value is the tooltip); focused it shows and edits the value as stored.
///
/// Keys: Enter or leaving the field commits what was typed; the app puts back the stored value (`discard_typing`)
/// on Esc or Ctrl+Z. Browse hides below 150 px.
///
/// # Use when
/// A property whose value is a file path (a model, a texture, an animation).
/// # Don't use when
/// The value names another asset: use `RefField`. A file picked from a fixed folder's listing: use `SuggestField`.
/// # Example
/// ```ignore
/// let model = cx.new(|cx| PathField::new("Model file", value, "default.xmodel_bin", window, cx));
/// model.update(cx, |f, cx| f.set_browse(Browse::Ready("Choose a file in model_export".into()), cx));
/// ```
pub struct PathField {
    label: SharedString,
    /// The value as stored.
    raw: SharedString,
    input: Entity<TextInput>,
    browse: Browse,
    locked: bool,
    inherited: bool,
    bounds: Bounds<Pixels>,
    /// The width the unfocused text was last fitted to.
    fitted: f32,
    focused: bool,
    /// Drawn boxed at rest instead of the quiet property-row look (`set_boxed`).
    boxed: bool,
    /// The pointer is over the field: its buttons show, as they do while the pointer is anywhere on its row.
    hovered: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PathEvent> for PathField {}

impl Focusable for PathField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

/// Room the field's padding and Browse button take from the text.
const CHROME: f32 = 52.;
const BROWSE_MIN_WIDTH: f32 = 150.;

impl PathField {
    /// `placeholder` shows while the value is empty (the default it means).
    pub fn new(
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let raw = value.into();
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder(placeholder);
            input.set_value(collapse_separators(&raw), window, cx);
            input
        });
        let focus = input.read(cx).focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Blur => this.left(window, cx),
                TextInputEvent::PressEnter { .. } => this.commit_typed(window, cx),
                _ => {}
            }),
            cx.on_focus_in(&focus, window, |this: &mut Self, window, cx| this.entered(window, cx)),
        ];
        PathField {
            label: label.into(),
            raw,
            input,
            browse: Browse::Disabled(SharedString::default()),
            locked: false,
            inherited: false,
            bounds: Bounds::default(),
            fitted: 0.,
            focused: false,
            boxed: false,
            hovered: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn value(&self) -> &SharedString {
        &self.raw
    }

    /// The stored value changed. Typing in progress is dropped unless the field has the keyboard.
    pub fn set_value(&mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let value = value.into();
        if value == self.raw {
            return;
        }
        let untouched = self.input.read(cx).value() == self.shown(&self.raw);
        self.raw = value;
        if !self.focused || untouched {
            self.show(window, cx);
        }
    }

    pub fn set_browse(&mut self, browse: Browse, cx: &mut Context<Self>) {
        if self.browse != browse {
            self.browse = browse;
            cx.notify();
        }
    }

    /// A shipped asset's field: shown, not edited.
    pub fn set_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        if self.locked != locked {
            self.locked = locked;
            cx.notify();
        }
    }

    /// Draws the field boxed at rest: the full well, its hairline and its Browse button always showing. Off (the default)
    /// it is quiet in a property row, the value on a whisper of a recess, and the well, its edge and its Browse button come
    /// up while the pointer is on the row or the field, or the field has focus. Turn it on for a field that sits
    /// outside a `PropertyRow`.
    pub fn set_boxed(&mut self, boxed: bool, cx: &mut Context<Self>) {
        if self.boxed != boxed {
            self.boxed = boxed;
            cx.notify();
        }
    }

    pub fn set_inherited(&mut self, inherited: bool, cx: &mut Context<Self>) {
        if self.inherited != inherited {
            self.inherited = inherited;
            cx.notify();
        }
    }

    /// What was typed differs from the stored value.
    pub fn has_typing(&self, cx: &App) -> bool {
        self.focused && self.input.read(cx).value() != self.raw
    }

    /// Esc or Ctrl+Z with typing pending throws the typing away. Returns whether there was any.
    pub fn discard_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.has_typing(cx) {
            return false;
        }
        let raw = self.raw.clone();
        self.input.update(cx, |input, cx| input.set_value(raw, window, cx));
        true
    }

    fn fit(&self) -> usize {
        let (size, ..) = Text::Mono.metrics();
        let char_width = f32::from(size) * 0.6;
        if self.bounds.size.width == px(0.) {
            return usize::MAX;
        }
        ((f32::from(self.bounds.size.width) - CHROME).max(0.) / char_width) as usize
    }

    /// The unfocused text.
    fn shown(&self, raw: &str) -> String {
        trim_front(&collapse_separators(raw), self.fit())
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = if self.focused { self.raw.to_string() } else { self.shown(&self.raw) };
        self.fitted = f32::from(self.bounds.size.width);
        self.input.update(cx, |input, cx| {
            if input.value() != text.as_str() {
                input.set_value(text, window, cx);
            }
        });
        cx.notify();
    }

    fn entered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focused = true;
        self.show(window, cx);
    }

    fn left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_typed(window, cx);
        self.focused = false;
        self.show(window, cx);
    }

    fn commit_typed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.focused {
            return;
        }
        let typed = self.input.read(cx).value();
        if typed != self.raw {
            self.raw = typed.clone();
            cx.emit(PathEvent::Commit(typed));
        }
    }
}

impl Render for PathField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let entity = cx.entity();
        let wide = f32::from(self.bounds.size.width) >= BROWSE_MIN_WIDTH || self.bounds.size.width == px(0.);
        let mut input = TextBox::new(&self.input).aria_label(self.label.clone()).disabled(self.locked).ghost(!self.boxed);
        let shown = self.boxed || self.hovered || self.focused;
        if wide && !self.locked {
            let (label, enabled) = match &self.browse {
                Browse::Ready(tip) => (tip.clone(), true),
                Browse::Disabled(why) => (why.clone(), false),
            };
            let mut button = div()
                .id("browse")
                .role(Role::Button)
                .aria_label(label.clone())
                .test_support()
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::tokens::Radius::Xs.px())
                .tooltip(super::tip(label));
            button = if enabled {
                button
                    .cursor_pointer()
                    .text_color(p.muted.hsla())
                    .hover(move |s| s.bg(p.hover.hsla()).text_color(p.fg.hsla()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(PathEvent::Browse);
                        }),
                    )
            } else {
                button.text_color(p.subtle.hsla())
            };
            input = input.suffix(button.child(crate::textbox::reveal(Icon::Folder.xsmall(), shown)));
        }
        let mut input = super::mono_input(input, super::field_height());
        if self.inherited {
            input = input.text_color(p.subtle.hsla());
        }
        let wrap = div().id("path").relative().w_full().on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            if this.hovered != *hovered {
                this.hovered = *hovered;
                cx.notify();
            }
        })).on_prepaint(move |bounds, window, cx| {
            entity.update(cx, |this, cx| {
                this.bounds = bounds;
                // A new width refits the unfocused text.
                if !this.focused && (f32::from(bounds.size.width) - this.fitted).abs() > 8. {
                    let entity = cx.entity();
                    window.defer(cx, move |window, cx| entity.update(cx, |this, cx| this.show(window, cx)));
                }
            })
        });
        let wrap = if !self.raw.is_empty() && !self.focused { wrap.tooltip(super::tip(self.raw.clone())) } else { wrap };
        wrap.child(input)
    }
}

#[cfg(test)]
mod tests {
    use super::{collapse_separators, trim_front};

    #[test]
    fn doubled_backslashes_read_as_one() {
        assert_eq!(collapse_separators("tbd\\\\s2\\\\car.xmod"), "tbd\\s2\\car.xmod");
        assert_eq!(collapse_separators("single\\kept"), "single\\kept");
    }

    #[test]
    fn a_long_path_loses_its_front() {
        assert_eq!(trim_front("weapons\\ar\\gun.xmodel_bin", 40), "weapons\\ar\\gun.xmodel_bin");
        assert_eq!(trim_front("weapons\\ar\\gun.xmodel_bin", 10), "…model_bin");
        assert_eq!(trim_front("abcdef", 4), "…def");
    }
}
