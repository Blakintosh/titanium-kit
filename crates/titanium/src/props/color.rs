//! `ColorSwatch` and its picker: a colour property.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::{Enter, Escape};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, DispatchPhase, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, Pixels, Point, Render, Rgba, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window, canvas, checkerboard, div, linear_color_stop, linear_gradient, px,
};

use super::scrub::{ScrubEvent, ScrubNumber};
use crate::textbox::TextBox;
use crate::field::{TextInput, TextInputEvent};
use crate::theme::{Palette, Theme};
use crate::tokens::{Radius, Space, Text};

/// A colour as hue (degrees, 0–360), saturation and value (0–1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn to_rgb(self) -> [f32; 3] {
        let h = (self.h.rem_euclid(360.)) / 60.;
        let c = self.v * self.s;
        let x = c * (1. - ((h % 2.) - 1.).abs());
        #[allow(clippy::cast_possible_truncation)]
        let (r, g, b) = match h as i32 {
            0 => (c, x, 0.),
            1 => (x, c, 0.),
            2 => (0., c, x),
            3 => (0., x, c),
            4 => (x, 0., c),
            _ => (c, 0., x),
        };
        let m = self.v - c;
        [r + m, g + m, b + m]
    }

    /// The hue, saturation and value of `rgb`. A grey has no hue and a black no saturation: those keep `keep`'s, so
    /// dragging through them doesn't lose where the user was.
    pub fn from_rgb([r, g, b]: [f32; 3], keep: Hsv) -> Hsv {
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        if max <= 0. {
            return Hsv { h: keep.h, s: keep.s, v: 0. };
        }
        let s = d / max;
        if d <= 1e-9 {
            return Hsv { h: keep.h, s, v: max };
        }
        let h = if max == r {
            60. * (((g - b) / d) % 6.)
        } else if max == g {
            60. * ((b - r) / d + 2.)
        } else {
            60. * ((r - g) / d + 4.)
        };
        Hsv { h: if h < 0. { h + 360. } else { h }, s, v: max }
    }
}

/// `#RRGGBB` for the colour (components clamped to 0–1).
pub(crate) fn to_hex([r, g, b, _]: [f32; 4]) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02X}{:02X}{:02X}", byte(r), byte(g), byte(b))
}

/// The hex field takes seven characters (`#RRGGBB`): `text` cut to that, or `None` when it already fits.
pub(crate) fn hex_limited(text: &str) -> Option<String> {
    (text.chars().count() > 7).then(|| text.chars().take(7).collect())
}

/// `#RRGGBB` or `RRGGBB` as 0–1 components.
pub(crate) fn parse_hex(text: &str) -> Option<[f32; 3]> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok().map(|b| f32::from(b) / 255.);
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// A component as the picker's fields show it: up to three decimals, no trailing zeros.
fn component_text(v: f32) -> SharedString {
    let text = format!("{v:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    SharedString::from(if text.is_empty() || text == "-" { "0".to_string() } else { text.to_string() })
}

pub(super) fn hsla([r, g, b]: [f32; 3], a: f32) -> Hsla {
    Rgba { r: r.clamp(0., 1.), g: g.clamp(0., 1.), b: b.clamp(0., 1.), a: a.clamp(0., 1.) }.into()
}

/// A colour as a row writes it: its hex, and its alpha as a percent when alpha is shown and isn't full ("#0A26B4 · 50%").
pub(super) fn value_text(rgba: [f32; 4], show_alpha: bool) -> String {
    let hex = to_hex(rgba);
    if show_alpha && rgba[3] < 1. - SAME_COLOUR { format!("{hex} · {:.0}%", rgba[3].clamp(0., 1.) * 100.) } else { hex }
}

/// Two colours are the same entry in a [`RecentColors`] when every component (alpha too) is within this.
const SAME_COLOUR: f32 = 1e-6;

fn same_colour(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= SAME_COLOUR)
}

/// The colours a set of [`ColorSwatch`]es were last set to through their pickers, newest first: the picker's
/// "Recent" row. A cheap handle: clones share one history.
///
/// Every swatch starts with a history of its own, so nothing leaks between properties, documents, windows or apps.
/// To share one across a document, take the first swatch's ([`ColorSwatch::recent_colors`]) and hand it to the rest
/// ([`ColorSwatch::set_recent_colors`]); it goes when the document's swatches do. There is no global history.
///
/// Colours are kept exactly as the record held them (no rounding to bytes), so taking one back writes the same
/// components it was set to.
#[derive(Clone, Default)]
pub struct RecentColors(Rc<RefCell<Vec<[f32; 4]>>>);

impl RecentColors {
    /// How many colours the history keeps: one row of 24 px wells across the picker.
    pub const CAPACITY: usize = 8;

    pub fn new() -> Self {
        Self::default()
    }

    /// The colours, newest first.
    pub fn colors(&self) -> Vec<[f32; 4]> {
        self.0.borrow().clone()
    }

    /// Puts `rgba` first. A colour already there moves to the front; the oldest falls off past [`Self::CAPACITY`].
    pub fn remember(&self, rgba: [f32; 4]) {
        let mut colors = self.0.borrow_mut();
        colors.retain(|c| !same_colour(*c, rgba));
        colors.insert(0, rgba);
        colors.truncate(Self::CAPACITY);
    }

    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// Whether `other` is a handle on the same history.
    pub fn is_shared_with(&self, other: &RecentColors) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// The user moved the colour. `continuous` is true for the square, the strips and their arrow keys (a drag, or a run
/// of key presses, is one undo step); false for a typed component, the hex field, the original swatch and a recent
/// colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorEvent {
    Change { rgba: [f32; 4], continuous: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Square,
    Hue,
    Alpha,
}

const NOT_A_COLOUR: &str = "Not a colour. Enter six hex digits, like #0A26B4.";
/// A click on the swatch this soon after the picker closed is the click that closed it, not a new one.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
const PICKER_WIDTH: f32 = 232.;
const SQUARE_HEIGHT: f32 = 148.;
const STRIP_HEIGHT: f32 = 12.;
/// A recent colour's well: the 24 × 24 minimum hit area. Eight of them and their 4 px gaps fit the picker's 232 px.
const RECENT_WELL: f32 = 24.;

/// A colour property: a swatch (the colour over a checkerboard, so alpha shows) that opens a picker.
///
/// The picker is 232 px wide: a saturation × brightness square, a hue strip, an alpha strip when alpha is shown, the
/// original colour (as it was when the picker opened) beside the current one with each one's hex under it (a click on
/// the original goes back), a row of recent colours once there are any ([`RecentColors`]), R, G, B (and A) as
/// [`ScrubNumber`]s from 0 to 1 in steps of 0.01, and the colour as hex. Every hex the picker shows (the captions,
/// the field, the swatch's tooltip and accessible value) is the one spelling of the colour, `#RRGGBB`; the components
/// themselves are never rounded to it.
///
/// Keys: Enter or Space on the swatch opens the picker with the keyboard on the square; arrows move the square 1%
/// (Shift 10%) and the strips with ←/→; Tab walks the picker; the recent row is one tab stop, ←/→ (Home, End) move
/// along it and Enter or Space takes the colour; Esc closes the picker and returns to the swatch. Hue and saturation
/// stay where the user put them through greys and black.
///
/// Closing a picker that changed the colour remembers the original and then the new colour in the swatch's
/// [`RecentColors`]. The row is read when the picker opens, so taking a recent colour moves nothing; the swatch
/// itself stays 36 px wide in any row.
///
/// [`Self::set_hex_shown`] writes the colour's hex beside the swatch (and its alpha as a percent when alpha is
/// shown), for a property row with room for it: the value reads without opening the picker.
///
/// # Use when
/// A colour property (`r g b a` floats).
/// # Don't use when
/// Picking from a few named colours: use `ChoiceField`.
/// # Example
/// ```ignore
/// let tint = cx.new(|cx| ColorSwatch::new("Tint", [1., 0.5, 0., 1.], true, window, cx));
/// ```
pub struct ColorSwatch {
    label: SharedString,
    rgba: [f32; 4],
    show_alpha: bool,
    /// The hex is written beside the swatch.
    show_hex: bool,
    disabled: Option<SharedString>,
    focus: FocusHandle,
    open: bool,
    closed_at: Option<Instant>,
    hsv: Hsv,
    was: [f32; 4],
    square_focus: FocusHandle,
    hue_focus: FocusHandle,
    alpha_focus: FocusHandle,
    was_focus: FocusHandle,
    recent: RecentColors,
    /// The history as it was when the picker opened: what the row draws.
    shown_recent: Vec<[f32; 4]>,
    recent_focus: Vec<FocusHandle>,
    /// The recent well that is the row's tab stop.
    recent_at: usize,
    fields: Vec<Entity<ScrubNumber>>,
    hex: Entity<TextInput>,
    hex_invalid: bool,
    /// The last change came from the hex field (its components are whole bytes over 255).
    from_hex: bool,
    drag: Option<Part>,
    parts: [Bounds<Pixels>; 3],
    swatch_bounds: Bounds<Pixels>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ColorEvent> for ColorSwatch {}

impl Focusable for ColorSwatch {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ColorSwatch {
    /// `label` is the property's label (the swatch's accessible name). `show_alpha` adds the alpha strip and field
    /// and draws the swatch with its alpha.
    pub fn new(label: impl Into<SharedString>, rgba: [f32; 4], show_alpha: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let names = ["R", "G", "B", "A"];
        let count = if show_alpha { 4 } else { 3 };
        let mut subscriptions = Vec::new();
        let fields: Vec<Entity<ScrubNumber>> = (0..count)
            .map(|i| {
                let field = cx.new(|cx| ScrubNumber::new(names[i], component_text(rgba[i]), window, cx));
                subscriptions.push(cx.subscribe_in(&field, window, move |this: &mut Self, _, event: &ScrubEvent, window, cx| {
                    this.component_event(i, event, window, cx);
                }));
                field
            })
            .collect();
        let hex = cx.new(|cx| {
            let mut input = TextInput::new(window, cx);
            input.set_value(to_hex(rgba), window, cx);
            input
        });
        subscriptions.push(cx.subscribe_in(&hex, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| match event {
            TextInputEvent::Blur => this.commit_hex(true, window, cx),
            TextInputEvent::Change => {
                // The hex field holds at most `#RRGGBB`.
                let text = this.hex.read(cx).value();
                if let Some(cut) = hex_limited(&text) {
                    this.hex.update(cx, |input, cx| input.set_value(cut, window, cx));
                }
                if this.hex_invalid {
                    this.hex_invalid = false;
                    cx.notify();
                }
            }
            _ => {}
        }));
        subscriptions.push(cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if !window.is_window_active() {
                this.close(cx);
            }
        }));
        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let part_focus = |cx: &mut Context<Self>| cx.focus_handle().tab_index(0).tab_stop(true);
        ColorSwatch {
            label: label.into(),
            rgba,
            show_alpha,
            show_hex: false,
            disabled: None,
            focus,
            open: false,
            closed_at: None,
            hsv: Hsv::from_rgb([rgba[0], rgba[1], rgba[2]], Hsv::default()),
            was: rgba,
            square_focus: part_focus(cx),
            hue_focus: part_focus(cx),
            alpha_focus: part_focus(cx),
            was_focus: part_focus(cx),
            recent: RecentColors::new(),
            shown_recent: Vec::new(),
            recent_focus: (0..RecentColors::CAPACITY).map(|_| cx.focus_handle().tab_index(0).tab_stop(false)).collect(),
            recent_at: 0,
            fields,
            hex,
            hex_invalid: false,
            from_hex: false,
            drag: None,
            parts: [Bounds::default(); 3],
            swatch_bounds: Bounds::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The colour as the record holds it. Hue and saturation the picker can't read from it (a grey, black) stay.
    pub fn set_rgba(&mut self, rgba: [f32; 4], window: &mut Window, cx: &mut Context<Self>) {
        let moved = rgba.iter().zip(self.rgba.iter()).any(|(a, b)| (a - b).abs() > 1e-5);
        self.rgba = rgba;
        if moved {
            self.hsv = Hsv::from_rgb([rgba[0], rgba[1], rgba[2]], self.hsv);
        }
        self.sync_fields(window, cx);
        cx.notify();
    }

    pub fn rgba(&self) -> [f32; 4] {
        self.rgba
    }

    /// Whether the latest [`ColorEvent`] came from the hex field, whose components are whole bytes over 255 (an app
    /// spells those with six significant digits, as a game tool reads them).
    pub fn from_hex(&self) -> bool {
        self.from_hex
    }

    /// Writes the colour's hex beside the swatch ("#9EC5E3", and "· 50%" after it when alpha is shown and isn't
    /// full). Off by default: the swatch alone is 36 px wide.
    pub fn set_hex_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.show_hex != shown {
            self.show_hex = shown;
            cx.notify();
        }
    }

    /// This swatch's history of recent colours. Hand it to the document's other swatches to share one row.
    pub fn recent_colors(&self) -> RecentColors {
        self.recent.clone()
    }

    /// Shares `recent` (a document's history) instead of the swatch's own. An open picker keeps the row it opened with.
    pub fn set_recent_colors(&mut self, recent: RecentColors, cx: &mut Context<Self>) {
        self.recent = recent;
        cx.notify();
    }

    pub fn set_disabled(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        self.disabled = reason;
        self.close(cx);
    }

    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (i, field) in self.fields.iter().enumerate() {
            let text = component_text(self.rgba[i]);
            field.update(cx, |f, cx| {
                if f.value() != &text {
                    f.set_value(text, window, cx);
                }
            });
        }
        let hex = to_hex(self.rgba);
        if !self.hex.read(cx).focus_handle(cx).is_focused(window) && self.hex.read(cx).value() != hex {
            self.hex.update(cx, |input, cx| input.set_value(hex, window, cx));
        }
    }

    /// Takes the colour on, shows it, and tells the app.
    fn write(&mut self, rgba: [f32; 4], continuous: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.rgba = rgba;
        self.sync_fields(window, cx);
        cx.emit(ColorEvent::Change { rgba, continuous });
        self.from_hex = false;
        cx.notify();
    }

    fn write_hsv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [r, g, b] = self.hsv.to_rgb();
        let round = |v: f32| (v * 1e6).round() / 1e6;
        self.write([round(r), round(g), round(b), self.rgba[3]], true, window, cx);
    }

    fn component_event(&mut self, i: usize, event: &ScrubEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mut rgba = self.rgba;
        match event {
            ScrubEvent::Step { steps, .. } => {
                #[allow(clippy::cast_possible_truncation)]
                let next = (f64::from(rgba[i]) + steps * 0.01).clamp(0., 1.) as f32;
                rgba[i] = (next * 1e6).round() / 1e6;
            }
            // Typed values are taken as typed, outside 0–1 too.
            ScrubEvent::Commit(text) => match text.replace(',', "").parse::<f32>() {
                Ok(v) => rgba[i] = v,
                Err(_) => return,
            },
            ScrubEvent::Cancel => return,
        }
        let continuous = matches!(event, ScrubEvent::Step { continuous: true, .. });
        if i < 3 {
            self.hsv = Hsv::from_rgb([rgba[0], rgba[1], rgba[2]], self.hsv);
        }
        self.write(rgba, continuous, window, cx);
    }

    fn commit_hex(&mut self, revert_if_invalid: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.hex.read(cx).value();
        let current = to_hex(self.rgba);
        match parse_hex(&text) {
            // The same colour keeps the text it was written with.
            Some(_) if text.trim().trim_start_matches('#').eq_ignore_ascii_case(current.trim_start_matches('#')) => {
                self.hex_invalid = false;
            }
            Some([r, g, b]) => {
                self.hex_invalid = false;
                self.hsv = Hsv::from_rgb([r, g, b], self.hsv);
                self.from_hex = true;
                self.rgba = [r, g, b, self.rgba[3]];
                self.sync_fields(window, cx);
                cx.emit(ColorEvent::Change { rgba: self.rgba, continuous: false });
                // `from_hex` stays set until the next change, so the app's handler (which runs after this update) sees it.
            }
            None if revert_if_invalid => {
                self.hex_invalid = false;
                self.hex.update(cx, |input, cx| input.set_value(current, window, cx));
            }
            None => self.hex_invalid = true,
        }
        cx.notify();
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.close(cx);
            return;
        }
        if self.disabled.is_some() || self.closed_at.is_some_and(|at| at.elapsed() < REOPEN_GUARD) {
            return;
        }
        self.open = true;
        self.was = self.rgba;
        self.shown_recent = self.recent.colors();
        self.recent_at = self.shown_recent.iter().position(|c| same_colour(*c, self.rgba)).unwrap_or(0);
        self.hsv = Hsv::from_rgb([self.rgba[0], self.rgba[1], self.rgba[2]], self.hsv);
        self.sync_fields(window, cx);
        // The keyboard starts on the square: arrows move the colour, Tab goes on to the strips and the fields.
        self.square_focus.focus(window, cx);
        cx.notify();
    }

    /// Opens the picker as Enter on the swatch would (the gallery's open story).
    pub(crate) fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            self.closed_at = None;
            self.toggle(window, cx);
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            if !same_colour(self.was, self.rgba) {
                // The original first, so the new colour ends up newest.
                self.recent.remember(self.was);
                self.recent.remember(self.rgba);
            }
            self.closed_at = Some(Instant::now());
            self.drag = None;
            cx.notify();
        }
    }

    fn pick(&mut self, part: Part, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let bounds = self.parts[part as usize];
        if bounds.size.width <= px(0.) {
            return;
        }
        let x = ((at.x - bounds.origin.x) / bounds.size.width).clamp(0., 1.);
        let y = ((at.y - bounds.origin.y) / bounds.size.height).clamp(0., 1.);
        match part {
            Part::Square => {
                self.hsv.s = x;
                self.hsv.v = 1. - y;
                self.write_hsv(window, cx);
            }
            Part::Hue => {
                self.hsv.h = x * 360.;
                self.write_hsv(window, cx);
            }
            Part::Alpha => {
                let mut rgba = self.rgba;
                rgba[3] = (x * 1e6).round() / 1e6;
                self.write(rgba, true, window, cx);
            }
        }
    }

    fn part_key(&mut self, part: Part, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        let step = if k.modifiers.shift { 0.1 } else { 0.01 };
        let (dx, dy) = match k.key.as_str() {
            "left" => (-step, 0.),
            "right" => (step, 0.),
            "up" if part == Part::Square => (0., step),
            "down" if part == Part::Square => (0., -step),
            _ => return,
        };
        cx.stop_propagation();
        match part {
            Part::Square => {
                self.hsv.s = (self.hsv.s + dx).clamp(0., 1.);
                self.hsv.v = (self.hsv.v + dy).clamp(0., 1.);
                self.write_hsv(window, cx);
            }
            Part::Hue => {
                self.hsv.h = (self.hsv.h + dx * 360.).clamp(0., 360.);
                self.write_hsv(window, cx);
            }
            Part::Alpha => {
                let mut rgba = self.rgba;
                rgba[3] = ((rgba[3] + dx).clamp(0., 1.) * 1e6).round() / 1e6;
                self.write(rgba, true, window, cx);
            }
        }
    }

    /// A press on the square or a strip: pick there, and keep picking while the button is down.
    fn press_part(&mut self, part: Part, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        cx.stop_propagation();
        let focus = match part {
            Part::Square => &self.square_focus,
            Part::Hue => &self.hue_focus,
            Part::Alpha => &self.alpha_focus,
        };
        focus.focus(window, cx);
        self.drag = Some(part);
        self.pick(part, event.position, window, cx);
    }

    /// The checkerboard behind anything with alpha: two quiet tones of the theme, 4 px cells.
    pub(super) fn checker(p: &Palette, window: &Window) -> gpui_kit::Div {
        div().bg(p.raised.hsla()).child(
            div().absolute().inset_0().bg(checkerboard(p.border_strong.hsla(), 4. * window.scale_factor())),
        )
    }

    fn render_part(&self, part: Part, focus: &FocusHandle, label: &'static str, value: String, window: &Window, cx: &mut Context<Self>) -> impl gpui_kit::Styled + gpui_kit::ParentElement + gpui_kit::StatefulInteractiveElement + IntoElement + use<> {
        let p = Theme::get(cx).palette;
        let entity = cx.entity();
        let height = if part == Part::Square { SQUARE_HEIGHT } else { STRIP_HEIGHT };
        let _ = window;
        div()
            .id(label)
            .role(Role::Slider)
            .aria_label(label)
            .aria_value(SharedString::from(value))
            .test_support()
            .track_focus(focus)
            .relative()
            .w_full()
            .h(px(height))
            .flex_none()
            .rounded(px(3.))
            .border_1()
            .border_color(p.border.hsla())
            .focus_visible(move |s| s.border_color(p.accent.hsla()))
            .overflow_hidden()
            .cursor_pointer()
            .on_prepaint(move |bounds, _, cx| entity.update(cx, |this, _| this.parts[part as usize] = bounds))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| this.press_part(part, event, window, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| this.part_key(part, event, window, cx)))
    }

    fn render_square(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let hue = hsla(Hsv { h: self.hsv.h, s: 1., v: 1. }.to_rgb(), 1.);
        let white = hsla([1., 1., 1.], 1.);
        let black = hsla([0., 0., 0.], 1.);

        let square_value = format!("Saturation {:.0}%, brightness {:.0}%", self.hsv.s * 100., self.hsv.v * 100.);
        let square = self
            .render_part(Part::Square, &self.square_focus.clone(), "Saturation and brightness", square_value, window, cx)
            .bg(hue)
            .tooltip(super::tip("Drag to pick. Arrow keys nudge (Shift: further)"))
            .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(white, 0.), linear_color_stop(white.opacity(0.), 1.))))
            .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(black.opacity(0.), 0.), linear_color_stop(black, 1.))))
            .child(
                div()
                    .absolute()
                    .size(px(10.))
                    .rounded_full()
                    .border_2()
                    .border_color(white)
                    .shadow_sm()
                    .left(gpui_kit::relative(self.hsv.s))
                    .top(gpui_kit::relative(1. - self.hsv.v))
                    .ml(px(-5.))
                    .mt(px(-5.)),
            );
        square.into_any_element()
    }

    /// The hue strip, and the alpha strip when alpha is shown.
    fn render_strips(&self, window: &Window, cx: &mut Context<Self>) -> (AnyElement, Option<AnyElement>) {
        let p = Theme::get(cx).palette;
        let [r, g, b, a] = self.rgba;
        let strip_marker = |at: f32| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(4.))
                .ml(px(-2.))
                .left(gpui_kit::relative(at))
                .rounded(px(1.))
                .border_1()
                .border_color(hsla([1., 1., 1.], 1.))
                .shadow_sm()
        };
        let hue_value = format!("{:.0}°", self.hsv.h);
        let mut hue_strip =
            self.render_part(Part::Hue, &self.hue_focus.clone(), "Hue", hue_value, window, cx).flex();
        for i in 0..6 {
            let from = hsla(Hsv { h: i as f32 * 60., s: 1., v: 1. }.to_rgb(), 1.);
            let to = hsla(Hsv { h: (i + 1) as f32 * 60., s: 1., v: 1. }.to_rgb(), 1.);
            hue_strip = hue_strip.child(div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))));
        }
        let hue_strip = hue_strip.child(strip_marker(self.hsv.h / 360.));

        let alpha_strip = self.show_alpha.then(|| {
            let alpha_value = format!("{:.0}%", a * 100.);
            self.render_part(Part::Alpha, &self.alpha_focus.clone(), "Alpha", alpha_value, window, cx)
                .child(Self::checker(&p, window).absolute().inset_0())
                .child(div().absolute().inset_0().bg(linear_gradient(
                    90.,
                    linear_color_stop(hsla([r, g, b], 0.), 0.),
                    linear_color_stop(hsla([r, g, b], 1.), 1.),
                )))
                .child(strip_marker(a.clamp(0., 1.)))
        });
        (hue_strip.into_any_element(), alpha_strip.map(IntoElement::into_any_element))
    }

    /// Was | now: the colour the picker opened on beside the colour it has made.
    fn render_compare(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = Theme::get(cx).palette;
        let [r, g, b, _] = self.rgba;
        let was = self.was;
        let shown_alpha = |c: [f32; 4]| if self.show_alpha { c[3] } else { 1. };
        let (now_hex, was_hex) = (to_hex(self.rgba), to_hex(was));
        let compare = div()
            .flex()
            .h(px(20.))
            .flex_none()
            .rounded(px(3.))
            .border_1()
            .border_color(p.border.hsla())
            .overflow_hidden()
            .child(
                div()
                    .id("was")
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("Original colour {was_hex}. Press to go back to it")))
                    .test_support()
                    .track_focus(&self.was_focus)
                    .relative()
                    .flex_1()
                    .cursor_pointer()
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .focus_visible(move |s| s.border_color(p.accent.hsla()))
                    .tooltip(super::tip("The colour when you opened this. Click to go back to it"))
                    .child(Self::checker(&p, window).absolute().inset_0())
                    .child(div().absolute().inset_0().bg(hsla([was[0], was[1], was[2]], shown_alpha(was))))
                    .on_click(cx.listener(move |this, _, window, cx| this.restore(window, cx)))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if crate::focus::is_press(event, &["enter", "space"]) {
                            cx.stop_propagation();
                            this.restore(window, cx);
                        }
                    })),
            )
            .child(
                div()
                    .id("now")
                    .role(Role::Image)
                    .aria_label(SharedString::from(format!("Current colour {now_hex}")))
                    .test_support()
                    .relative()
                    .flex_1()
                    .tooltip(super::tip("The colour now"))
                    .child(Self::checker(&p, window).absolute().inset_0())
                    .child(div().absolute().inset_0().bg(hsla([r, g, b], shown_alpha(self.rgba)))),
            );
        let (caption, caption_line, _, ui) = Text::Caption.metrics();
        let (mono, mono_line, _, code) = Text::MonoSmall.metrics();
        // Each half's word and its hex, under its own swatch.
        let named = |id: &'static str, word: &'static str, hex: String| {
            div()
                .id(id)
                .test_support()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(Space::S1.px())
                .child(div().text_size(caption).line_height(caption_line).font_family(ui.family()).text_color(p.muted.hsla()).child(word))
                .child(div().text_size(mono).line_height(mono_line).font_family(code.family()).text_color(p.fg.hsla()).child(hex))
        };
        div()
            .flex()
            .flex_col()
            .gap(Space::S0_5.px())
            .child(compare)
            .child(div().flex().child(named("was-hex", "Original", was_hex)).child(named("now-hex", "Current", now_hex)))
            .into_any_element()
    }

    /// The recent colours: one tab stop, arrows along it, Enter or Space takes one. `None` while there are none.
    fn render_recent(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.shown_recent.is_empty() {
            return None;
        }
        let p = Theme::get(cx).palette;
        let (caption, caption_line, _, ui) = Text::Caption.metrics();
        let at = self.recent_at.min(self.shown_recent.len() - 1);
        let mut wells = div().flex().gap(Space::S1.px());
        for (i, &rgba) in self.shown_recent.iter().enumerate() {
            let focus = self.recent_focus[i].clone().tab_stop(i == at);
            let current = same_colour(self.rgba_as_shown(rgba), self.rgba);
            let alpha = if self.show_alpha { rgba[3] } else { 1. };
            let hex = to_hex(rgba);
            let name = if self.show_alpha { format!("Recent colour {hex}, alpha {:.0}%", rgba[3] * 100.) } else { format!("Recent colour {hex}") };
            let mut well = div()
                .id(("recent", i))
                .role(Role::Button)
                .aria_label(SharedString::from(name))
                .aria_selected(current)
                .test_support()
                .track_focus(&focus)
                .relative()
                .size(px(RECENT_WELL))
                .flex_none()
                .rounded(Radius::Xs.px())
                .overflow_hidden()
                .cursor_pointer()
                .border_1()
                .border_color(if current { p.fg.hsla() } else { p.border.hsla() })
                .focus_visible(move |s| s.border_color(p.accent.hsla()))
                .tooltip(super::tip(SharedString::from(format!("{hex} · click to use"))))
                .child(Self::checker(&p, window).absolute().inset_0())
                .child(div().absolute().inset_0().bg(hsla([rgba[0], rgba[1], rgba[2]], alpha)));
            if current {
                // The colour in use: the text colour's edge and a ground-coloured line inside it, so it reads on
                // any colour and is a shape, not only a hue.
                well = well.child(div().absolute().inset_0().border_1().border_color(p.base.hsla()));
            }
            wells = wells.child(
                well.on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.recent_at = i;
                    this.recent_focus[i].focus(window, cx);
                    this.take_recent(i, window, cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| this.recent_key(i, event, window, cx))),
            );
        }
        Some(
            div()
                .id("recent")
                .role(Role::Group)
                .aria_label("Recent colours")
                .test_support()
                .flex()
                .flex_col()
                .gap(Space::S0_5.px())
                .child(div().text_size(caption).line_height(caption_line).font_family(ui.family()).text_color(p.muted.hsla()).child("Recent"))
                .child(wells)
                .into_any_element(),
        )
    }

    /// A recent colour as this swatch takes it: a swatch without alpha keeps its own.
    fn rgba_as_shown(&self, rgba: [f32; 4]) -> [f32; 4] {
        if self.show_alpha { rgba } else { [rgba[0], rgba[1], rgba[2], self.rgba[3]] }
    }

    fn take_recent(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&rgba) = self.shown_recent.get(i) else { return };
        let rgba = self.rgba_as_shown(rgba);
        if !same_colour(rgba, self.rgba) {
            self.hsv = Hsv::from_rgb([rgba[0], rgba[1], rgba[2]], self.hsv);
            self.write(rgba, false, window, cx);
        }
    }

    fn recent_key(&mut self, i: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if crate::focus::is_press(event, &["enter", "space"]) {
            cx.stop_propagation();
            self.take_recent(i, window, cx);
            return;
        }
        let k = &event.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform || k.modifiers.shift {
            return;
        }
        let last = self.shown_recent.len().saturating_sub(1);
        let to = match k.key.as_str() {
            "left" => i.saturating_sub(1),
            "right" => (i + 1).min(last),
            "home" => 0,
            "end" => last,
            _ => return,
        };
        cx.stop_propagation();
        self.recent_at = to;
        self.recent_focus[to].focus(window, cx);
        cx.notify();
    }

    /// R, G, B (A) and hex, each with its label.
    fn render_values(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = Theme::get(cx).palette;
        let (caption, caption_line, _, ui) = Text::Caption.metrics();
        let row = |label: &'static str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .w(px(32.))
                        .flex_none()
                        .text_size(caption)
                        .line_height(caption_line)
                        .font_family(ui.family())
                        .text_color(p.muted.hsla())
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(control))
        };
        let names = ["R", "G", "B", "A"];
        let fields: Vec<AnyElement> =
            self.fields.iter().enumerate().map(|(i, f)| row(names[i], f.clone().into_any_element()).into_any_element()).collect();
        let mut hex_input = super::mono_input(TextBox::new(&self.hex).aria_label("Hex colour"), super::field_height());
        if self.hex_invalid {
            hex_input = hex_input.focus_bordered(false).border_color(p.danger.hsla());
        }
        let mut hex = div()
            .id("hex")
            .w_full()
            .on_action(cx.listener(|this, _: &Enter, window, cx| {
                this.commit_hex(false, window, cx);
                this.hex.update(cx, |input, cx| input.select_all(window, cx));
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                let current = to_hex(this.rgba);
                if this.hex.read(cx).value() == current {
                    // Nothing typed: Esc goes on to close the picker.
                    cx.propagate();
                } else {
                    this.hex_invalid = false;
                    this.hex.update(cx, |input, cx| input.set_value(current, window, cx));
                    cx.notify();
                }
            }))
            .child(hex_input);
        if self.hex_invalid {
            hex = hex.tooltip(super::tip(NOT_A_COLOUR));
        }
        let mut values = fields;
        values.push(row("Hex", hex.into_any_element()).into_any_element());
        values
    }

    fn render_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let square = self.render_square(window, cx);
        let (hue_strip, alpha_strip) = self.render_strips(window, cx);
        let compare = self.render_compare(window, cx);
        let recent = self.render_recent(window, cx);
        let values = self.render_values(cx);
        let entity = cx.entity();
        let dragging = self.drag;
        let mut card = super::popup::card(cx)
            .id("picker")
            .role(Role::Dialog)
            .aria_label(SharedString::from(format!("{} colour", self.label)))
            .test_support()
            .w(px(PICKER_WIDTH + 24.))
            .p(px(12.))
            .gap(px(6.))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // A press on the swatch closes the picker through the swatch (which knows not to reopen it).
                if !this.swatch_bounds.contains(&event.position) {
                    this.close(cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // Esc that no field claimed (to cancel its typing) closes the picker and returns to the swatch.
                if crate::focus::is_press(event, &["escape"]) {
                    cx.stop_propagation();
                    this.close(cx);
                    this.focus.focus(window, cx);
                }
            }))
            // From a text box Esc is the box's action, not a key press, and the key handler above never sees it.
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close(cx);
                this.focus.focus(window, cx);
            }))
            .child(square)
            .child(div().h(px(4.)))
            .child(hue_strip)
            .children(alpha_strip)
            .child(div().h(px(2.)))
            .child(compare)
            .children(recent)
            .child(div().h(px(2.)))
            .children(values);
        if let Some(part) = dragging {
            // While the button is down the picker follows the pointer anywhere in the window.
            card = card.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moved = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture && event.pressed_button == Some(MouseButton::Left) {
                                moved.update(cx, |this, cx| this.pick(part, event.position, window, cx));
                            }
                        });
                        let released = entity.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                released.update(cx, |this, cx| {
                                    this.drag = None;
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        card.into_any_element()
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.was;
        if was != self.rgba {
            self.hsv = Hsv::from_rgb([was[0], was[1], was[2]], self.hsv);
            self.write(was, false, window, cx);
        }
    }
}

impl Render for ColorSwatch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let enabled = self.disabled.is_none();
        let focus = self.focus.clone().tab_stop(enabled);
        let [r, g, b, a] = self.rgba;
        let alpha = if self.show_alpha { a } else { 1. };
        let entity = cx.entity();
        let chip = div()
            .relative()
            .w(px(30.))
            .h(px(16.))
            .rounded(px(2.))
            .overflow_hidden()
            .border_1()
            .border_color(p.border_strong.hsla())
            .child(Self::checker(&p, window).absolute().inset_0())
            .child(div().absolute().inset_0().bg(hsla([r, g, b], alpha)));
        let mut swatch = div()
            .id("swatch")
            .role(Role::ColorWell)
            .aria_label(self.label.clone())
            .aria_value(SharedString::from(to_hex(self.rgba)))
            .aria_expanded(self.open)
            .test_support()
            .track_focus(&focus)
            .relative()
            .w(px(36.))
            .h(super::field_height())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(if self.open { p.accent.hsla() } else { p.border_strong.hsla() })
            .focus_visible(move |s| s.border_color(p.accent.hsla()))
            .bg(p.raised.hsla())
            .on_prepaint(move |bounds, _, cx| entity.update(cx, |this, _| this.swatch_bounds = bounds))
            .child(chip);
        if let Some(reason) = self.disabled.clone() {
            swatch = swatch.opacity(0.45).tooltip(super::tip(reason));
        } else {
            swatch = swatch
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover.hsla()))
                .tooltip(super::tip(SharedString::from(format!("{} · click to pick", to_hex(self.rgba)))))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.focus.focus(window, cx);
                    this.toggle(window, cx);
                }))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    // Only the swatch's own keys: the picker's fields sit inside it and type spaces of their own.
                    if this.focus.is_focused(window) && crate::focus::is_press(event, &["enter", "space"]) {
                        cx.stop_propagation();
                        this.toggle(window, cx);
                    }
                }));
        }
        if self.open {
            swatch = swatch.child(super::popup::below(self.render_picker(window, cx)));
        }
        // The value in words beside the well: mono, quieter than a typed value, and never a second target.
        let hex = self.show_hex.then(|| {
            let (size, line, _, mono) = Text::MonoSmall.metrics();
            div()
                .id("swatch-hex")
                .test_support()
                .flex_none()
                .text_size(size)
                .line_height(line)
                .font_family(mono.family())
                .text_color(if enabled { p.muted.hsla() } else { p.subtle.hsla() })
                .child(SharedString::from(value_text(self.rgba, self.show_alpha)))
        });
        div().flex().items_center().gap(Space::S2.px()).child(swatch).children(hex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips() {
        for rgb in [[1., 0., 0.], [0.2, 0.6, 0.4], [0.04, 0.15, 0.71], [1., 1., 1.]] {
            let back = Hsv::from_rgb(rgb, Hsv::default()).to_rgb();
            for (a, b) in rgb.iter().zip(back.iter()) {
                assert!((a - b).abs() < 1e-5, "{rgb:?} → {back:?}");
            }
        }
    }

    #[test]
    fn grey_keeps_hue_and_black_keeps_saturation() {
        let keep = Hsv { h: 210., s: 0.7, v: 0.5 };
        let grey = Hsv::from_rgb([0.5, 0.5, 0.5], keep);
        assert_eq!((grey.h, grey.v), (210., 0.5));
        assert!(grey.s.abs() < 1e-6);
        let black = Hsv::from_rgb([0., 0., 0.], keep);
        assert_eq!((black.h, black.s, black.v), (210., 0.7, 0.));
    }

    #[test]
    fn the_hex_field_holds_seven_characters() {
        assert_eq!(hex_limited("#0A26B4"), None);
        assert_eq!(hex_limited("#0A26B4F").as_deref(), Some("#0A26B4"));
    }

    #[test]
    fn hex_reads_six_digits_with_or_without_the_hash() {
        assert_eq!(to_hex([0.04, 0.149, 0.706, 1.]), "#0A26B4");
        let [r, g, b] = parse_hex("#0A26B4").unwrap_or_default();
        assert_eq!(to_hex([r, g, b, 1.]), "#0A26B4");
        assert!(parse_hex("0a26b4").is_some());
        for bad in ["", "#0A26B", "#0A26B4F", "#GG0000", "0A 26B4"] {
            assert!(parse_hex(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn recent_colours_are_newest_first_exact_unique_and_capped() {
        let recent = RecentColors::new();
        let odd = [0.039, 0.149, 0.706, 0.5];
        recent.remember(odd);
        recent.remember([1., 0.5, 0., 1.]);
        recent.remember(odd);
        assert_eq!(recent.colors(), vec![odd, [1., 0.5, 0., 1.]], "a colour seen again moves to the front, once");
        assert_eq!(recent.colors()[0], odd, "kept as the record held it, not rounded to bytes");
        recent.remember([0.039, 0.149, 0.706, 0.25]);
        assert_eq!(recent.colors().len(), 3, "the same RGB with another alpha is another colour");
        #[allow(clippy::cast_precision_loss)]
        for i in 0..20 {
            recent.remember([i as f32 / 20., 0., 0., 1.]);
        }
        assert_eq!(recent.colors().len(), RecentColors::CAPACITY);
        assert_eq!(recent.colors()[0], [19. / 20., 0., 0., 1.]);
        assert!(recent.clone().is_shared_with(&recent), "clones are one history");
        assert!(!RecentColors::new().is_shared_with(&recent), "a new one is its own");
        recent.clear();
        assert!(recent.colors().is_empty());
    }

    #[test]
    fn a_rows_colour_reads_as_hex_with_its_alpha_only_when_that_says_something() {
        assert_eq!(value_text([0.039, 0.149, 0.706, 0.5], true), "#0A26B4 · 50%");
        assert_eq!(value_text([0.039, 0.149, 0.706, 0.5], false), "#0A26B4", "a colour without alpha shows none");
        assert_eq!(value_text([1., 1., 1., 1.], true), "#FFFFFF", "full alpha goes without saying");
    }

    #[test]
    fn eight_recent_wells_fit_the_picker() {
        #[allow(clippy::cast_precision_loss)]
        let row = RecentColors::CAPACITY as f32 * RECENT_WELL + (RecentColors::CAPACITY - 1) as f32 * (Space::S1.px() / px(1.));
        assert!(row <= PICKER_WIDTH, "{row}");
        const { assert!(RECENT_WELL >= 24., "the hit area is 24 × 24 at least") };
    }

    fn open_picker(swatch: &Entity<ColorSwatch>, window: gpui_kit::AnyWindowHandle, cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        cx.update_window(window, |_, window, cx| {
            swatch.update(cx, |s, _| s.closed_at = None);
            window.render_frame(cx);
            swatch.read(cx).focus_handle(cx).focus(window, cx);
            window.press("enter", cx);
            window.render_frame(cx);
            assert!(swatch.read(cx).open, "Enter opens the picker");
        })
        .expect("window");
    }

    #[gpui_kit::test]
    fn closing_a_changed_picker_remembers_the_original_then_the_new_colour_and_the_row_takes_one_back_exactly(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::test::TestWindowExt as _;
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let original = [0.039, 0.149, 0.706, 0.5];
        let window = cx.add_window(|window, cx| ColorSwatch::new("Tint", original, true, window, cx));
        let swatch = window.root(cx).expect("root");
        let any = window.into();
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let _sub = cx.update(|cx| cx.subscribe(&swatch, move |_, e: &ColorEvent, _| sink.borrow_mut().push(*e)));

        open_picker(&swatch, any, cx);
        cx.update_window(any, |_, window, cx| {
            assert!(window.try_find("recent").is_none(), "no row until there is a history: the picker stays compact");
            assert!(window.try_find("was-hex").is_some() && window.try_find("now-hex").is_some(), "both hexes are shown");
            window.press("right", cx);
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .expect("window");
        let (moved, recent) = swatch.read_with(cx, |s, _| (s.rgba(), s.recent_colors().colors()));
        assert_ne!(moved, original);
        assert_eq!(recent, vec![moved, original], "the new colour, then the original, each exactly");

        // Closing without a change remembers nothing new.
        open_picker(&swatch, any, cx);
        cx.update_window(any, |_, window, cx| {
            assert!(window.try_find("recent").is_some(), "the row is there once there is a history");
            assert_eq!(swatch.read(cx).recent_at, 0, "the row's tab stop starts on the colour in use");
            // ← stays on the first, → and End walk the row, Enter takes the original back.
            let first = swatch.read(cx).recent_focus[0].clone();
            first.focus(window, cx);
            window.press("left", cx);
            assert_eq!(swatch.read(cx).recent_at, 0);
            window.press("end", cx);
            assert_eq!(swatch.read(cx).recent_at, 1);
            assert!(swatch.read(cx).recent_focus[1].is_focused(window), "the keyboard moves with the tab stop");
            window.press("enter", cx);
        })
        .expect("window");
        assert_eq!(swatch.read_with(cx, |s, _| s.rgba()), original, "a recent colour comes back with every digit");
        assert!(
            matches!(events.borrow().last(), Some(ColorEvent::Change { rgba, continuous: false }) if *rgba == original),
            "taking a recent colour is one undo step"
        );
        cx.update_window(any, |_, window, cx| {
            window.press("space", cx);
            window.render_frame(cx);
        })
        .expect("window");
        let count = events.borrow().len();
        assert_eq!(count, 2, "Space on the colour already in use changes nothing");
    }

    #[gpui_kit::test]
    fn a_swatch_without_alpha_keeps_its_own_and_a_shared_history_is_one_row(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| ColorSwatch::new("Glow", [1., 0.5, 0., 1.], false, window, cx));
        let glow = window.root(cx).expect("root");
        let any = window.into();
        let shared = RecentColors::new();
        shared.remember([0.2, 0.4, 0.6, 0.3]);
        glow.update(cx, |s, cx| s.set_recent_colors(shared.clone(), cx));
        assert!(glow.read_with(cx, |s, _| s.recent_colors().is_shared_with(&shared)));
        open_picker(&glow, any, cx);
        cx.update_window(any, |_, window, cx| glow.update(cx, |s, cx| s.take_recent(0, window, cx))).expect("window");
        assert_eq!(glow.read_with(cx, |s, _| s.rgba()), [0.2, 0.4, 0.6, 1.], "RGB taken, its own alpha kept");
        cx.update_window(any, |_, _, cx| glow.update(cx, |s, cx| s.close(cx))).expect("window");
        assert_eq!(shared.colors()[0], [0.2, 0.4, 0.6, 1.], "and the shared history learns it");
    }

    #[test]
    fn components_show_three_decimals_at_most() {
        assert_eq!(component_text(1.), "1");
        assert_eq!(component_text(0.5), "0.5");
        assert_eq!(component_text(0.12345), "0.123");
        assert_eq!(component_text(0.), "0");
    }
}
