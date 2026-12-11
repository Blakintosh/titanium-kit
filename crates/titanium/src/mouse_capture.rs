//! `MouseCapture`: a field that records the next mouse button pressed with its modifiers (a mouse binding), like `KeyCapture` does for keys.

use std::fmt;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::icon::Icon;
use crate::textbox::WellExt as _;
use crate::theme::Theme;
use crate::tokens::{Radius, Text};

/// The mouse buttons a binding can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButtonKind {
    Left,
    Middle,
    Right,
}

impl MouseButtonKind {
    fn word(self) -> &'static str {
        match self {
            MouseButtonKind::Left => "left",
            MouseButtonKind::Middle => "middle",
            MouseButtonKind::Right => "right",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word {
            "left" => Some(MouseButtonKind::Left),
            "middle" => Some(MouseButtonKind::Middle),
            "right" => Some(MouseButtonKind::Right),
            _ => None,
        }
    }

    /// GPUI's button, `None` for the ones a binding can't use (back, forward, navigate).
    pub fn from_gpui(button: MouseButton) -> Option<Self> {
        match button {
            MouseButton::Left => Some(MouseButtonKind::Left),
            MouseButton::Middle => Some(MouseButtonKind::Middle),
            MouseButton::Right => Some(MouseButtonKind::Right),
            MouseButton::Navigate(_) => None,
        }
    }
}

/// A mouse button with the Ctrl, Alt and Shift held when it was pressed. Its text form is `ctrl-alt-shift-<button>` (`ctrl-shift-middle`), modifiers
/// in that order, the way [`binding_text`](crate::key_capture::binding_text) spells keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MouseChord {
    pub button: MouseButtonKind,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl MouseChord {
    pub fn new(button: MouseButtonKind) -> Self {
        MouseChord { button, ctrl: false, alt: false, shift: false }
    }

    /// The chord a press makes, `None` for a button bindings don't use.
    pub fn from_press(button: MouseButton, modifiers: Modifiers) -> Option<Self> {
        Some(MouseChord { button: MouseButtonKind::from_gpui(button)?, ctrl: modifiers.control, alt: modifiers.alt, shift: modifiers.shift })
    }

    /// Reads the text form (`Ctrl-Shift-Middle` also reads: case is ignored, modifiers may come in any order, none twice).
    pub fn parse(text: &str) -> Option<Self> {
        let lower = text.trim().to_ascii_lowercase();
        let mut parts: Vec<&str> = lower.split('-').collect();
        let button = MouseButtonKind::from_word(parts.pop()?)?;
        let mut chord = MouseChord::new(button);
        for part in parts {
            let flag = match part {
                "ctrl" => &mut chord.ctrl,
                "alt" => &mut chord.alt,
                "shift" => &mut chord.shift,
                _ => return None,
            };
            if std::mem::replace(flag, true) {
                return None;
            }
        }
        Some(chord)
    }

    /// For people: `Ctrl+Shift+Middle Click`.
    pub fn label(&self) -> String {
        let mut out = String::new();
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")] {
            if on {
                out.push_str(name);
                out.push('+');
            }
        }
        let button = match self.button {
            MouseButtonKind::Left => "Left",
            MouseButtonKind::Middle => "Middle",
            MouseButtonKind::Right => "Right",
        };
        out.push_str(button);
        out.push_str(" Click");
        out
    }
}

impl fmt::Display for MouseChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [(self.ctrl, "ctrl"), (self.alt, "alt"), (self.shift, "shift")] {
            if on {
                write!(f, "{name}-")?;
            }
        }
        f.write_str(self.button.word())
    }
}

/// What a [`MouseCapture`] tells the app. It never changes its own value: the app checks the chord and calls [`MouseCapture::set_value`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MouseCaptureEvent {
    /// A button was pressed while the field was waiting for one.
    Captured(MouseChord),
    /// The clear button, or Delete / Backspace while the field is waiting.
    Cleared,
}

/// What the field does with a press, given whether it is waiting (focused).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    /// The press that arms the field: it takes the keyboard and records nothing.
    Arm,
    Record(MouseChord),
    /// A button bindings don't use.
    Ignore,
}

fn press_action(armed: bool, button: MouseButton, modifiers: Modifiers) -> Press {
    if !armed {
        return Press::Arm;
    }
    MouseChord::from_press(button, modifiers).map_or(Press::Ignore, Press::Record)
}

/// A mouse-binding field (the mouse twin of `KeyCapture`): click it to make it wait, then press a button with any of Ctrl, Alt and Shift held
/// and that chord is captured. Esc stops waiting; Delete or Backspace while waiting, or the clear button, empties it.
///
/// # Use when
/// The user binds a mouse button to something (a viewport's camera controls, a mouse-bindings table).
/// # Don't use when
/// Binding a key: use `KeyCapture`.
pub struct MouseCapture {
    label: SharedString,
    value: SharedString,
    focus: FocusHandle,
}

impl EventEmitter<MouseCaptureEvent> for MouseCapture {}

impl Focusable for MouseCapture {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MouseCapture {
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        MouseCapture { label: label.into(), value: value.into(), focus: cx.focus_handle() }
    }

    /// The chord shown (the app's spelling, `Ctrl+Shift+Middle Click`); empty for none.
    pub fn set_value(&mut self, value: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.value = value.into();
        cx.notify();
    }

    pub fn value(&self) -> &SharedString {
        &self.value
    }

    /// Asks the app to empty the binding, as the clear button does.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        cx.emit(MouseCaptureEvent::Cleared);
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match press_action(self.focus.is_focused(window), event.button, event.modifiers) {
            Press::Arm => self.focus.focus(window, cx),
            Press::Record(chord) => {
                cx.emit(MouseCaptureEvent::Captured(chord));
                // One chord per arming: the next press arms again.
                window.blur(cx);
            }
            Press::Ignore => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                window.blur(cx);
                cx.stop_propagation();
            }
            "delete" | "backspace" => {
                self.clear(cx);
                window.blur(cx);
                cx.stop_propagation();
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Render for MouseCapture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let armed = self.focus.is_focused(window);
        let shown: SharedString = match (self.value.is_empty(), armed) {
            (_, true) => "Press a mouse button".into(),
            (true, false) => "No mouse binding".into(),
            (false, false) => self.value.clone(),
        };
        let (size, line, _, face) = Text::Mono.metrics();
        let dim = self.value.is_empty() || armed;
        let clear = (!self.value.is_empty()).then(|| {
            let hover = p.hover.hsla();
            div()
                .id(SharedString::from(format!("{}-clear", self.label)))
                .role(Role::Button)
                .aria_label("Clear mouse binding")
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(Radius::Xs.px())
                .text_color(p.muted.hsla())
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                // The clear button's press is its own: it must not be read as a chord.
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.clear(cx);
                    cx.stop_propagation();
                }))
                .child(Icon::Close.xsmall())
        });
        div()
            .id(self.label.clone())
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_value(self.value.clone())
            .track_focus(&self.focus)
            .w_full()
            .h(crate::props::field_height())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.))
            .px(px(8.))
            // A well like any field: what it captures is typed in, not clicked.
            .well(crate::textbox::Well { ghost: false, ring: armed, live: true, dim: false }, cx)
            .when(armed, |d| d.border_color(p.accent.hsla()))
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(if dim { p.subtle.hsla() } else { p.fg.hsla() })
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::press))
            .on_key_down(cx.listener(Self::key))
            .child(div().flex_1().min_w_0().truncate().child(shown))
            .children(clear)
    }
}

/// A mouse-binding field wired to a model that applies its events the way an app does, with the last event shown.
struct MouseDemo {
    field: gpui_kit::Entity<MouseCapture>,
    last: SharedString,
    _sub: gpui_kit::Subscription,
}

impl Render for MouseDemo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::primitives::vstack()
            .gap(crate::tokens::Space::S2)
            .width(crate::tokens::Width::Picker430)
            .child(self.field.clone())
            .child(crate::primitives::text(Text::Caption, self.last.clone()))
    }
}

pub fn stories() -> crate::story::Stories {
    vec![crate::story::Story {
        name: "mouse-capture/field",
        render: |window, cx| {
            window
                .use_keyed_state("mouse-capture-demo", cx, |window, cx| {
                    let field = cx.new(|cx| MouseCapture::new("Orbit", "Alt+Left Click", window, cx));
                    let sub = cx.subscribe_in(&field, window, |this: &mut MouseDemo, field, event: &MouseCaptureEvent, _, cx| {
                        let (value, last): (SharedString, SharedString) = match event {
                            MouseCaptureEvent::Captured(chord) => (chord.label().into(), format!("captured {chord}").into()),
                            MouseCaptureEvent::Cleared => (SharedString::default(), "cleared".into()),
                        };
                        field.update(cx, |f, cx| f.set_value(value, cx));
                        this.last = last;
                        cx.notify();
                    });
                    MouseDemo { field, last: "Click the field, then press a button".into(), _sub: sub }
                })
                .into_any_element()
        },
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(ctrl: bool, alt: bool, shift: bool) -> Modifiers {
        Modifiers { control: ctrl, alt, shift, ..Modifiers::default() }
    }

    #[test]
    fn a_chord_spells_modifiers_in_ctrl_alt_shift_order() {
        let chord = MouseChord::from_press(MouseButton::Middle, mods(true, false, true)).unwrap();
        assert_eq!(chord.to_string(), "ctrl-shift-middle");
        assert_eq!(chord.label(), "Ctrl+Shift+Middle Click");
        assert_eq!(MouseChord::new(MouseButtonKind::Left).to_string(), "left");
        assert_eq!(MouseChord::from_press(MouseButton::Right, mods(true, true, true)).unwrap().to_string(), "ctrl-alt-shift-right");
    }

    #[test]
    fn a_chord_reads_back_what_it_wrote() {
        for button in [MouseButtonKind::Left, MouseButtonKind::Middle, MouseButtonKind::Right] {
            for bits in 0..8u8 {
                let chord = MouseChord { button, ctrl: bits & 1 != 0, alt: bits & 2 != 0, shift: bits & 4 != 0 };
                assert_eq!(MouseChord::parse(&chord.to_string()), Some(chord));
            }
        }
    }

    #[test]
    fn parsing_ignores_case_and_order_and_refuses_nonsense() {
        let want = MouseChord { button: MouseButtonKind::Middle, ctrl: true, alt: false, shift: true };
        assert_eq!(MouseChord::parse("Shift-CTRL-Middle"), Some(want));
        assert_eq!(MouseChord::parse(" ctrl-shift-middle "), Some(want));
        assert_eq!(MouseChord::parse(""), None);
        assert_eq!(MouseChord::parse("ctrl"), None);
        assert_eq!(MouseChord::parse("ctrl-ctrl-left"), None);
        assert_eq!(MouseChord::parse("ctrl-wheel"), None);
        assert_eq!(MouseChord::parse("super-left"), None);
        assert_eq!(MouseChord::parse("left-ctrl"), None);
    }

    #[test]
    fn the_first_press_arms_and_the_next_records() {
        assert_eq!(press_action(false, MouseButton::Right, mods(true, false, false)), Press::Arm);
        assert_eq!(
            press_action(true, MouseButton::Right, mods(true, false, false)),
            Press::Record(MouseChord { button: MouseButtonKind::Right, ctrl: true, alt: false, shift: false })
        );
        assert_eq!(press_action(true, MouseButton::Navigate(gpui_kit::NavigationDirection::Back), mods(false, false, false)), Press::Ignore);
    }
}
