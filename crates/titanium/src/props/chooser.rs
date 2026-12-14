//! `ColorChooser`: a colour picked with hue / saturation / luminance sliders, an alpha slider, exact R G B A numbers, a `#RRGGBB` name, and rows of swatches.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use super::color::{parse_hex, to_hex};
use super::scrub::{ScrubEvent, ScrubNumber, is_number};
use crate::field::{TextField, TextInput, TextInputEvent, text_input};
use crate::primitives::{hstack, text, vstack};
use crate::slider::{Slider, SliderChange};
use crate::theme::{Fg, Theme};
use crate::tokens::{Radius, Space, Text};

/// A colour as hue (degrees, 0–360), saturation and luminance (0–1), as `QColor::getHslF` gives them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsl {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

impl Hsl {
    /// The HSL of an RGB colour (components 0–1). A grey keeps hue 0.
    pub fn from_rgb([r, g, b]: [f32; 3]) -> Hsl {
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) * 0.5;
        let d = max - min;
        if d <= f32::EPSILON {
            return Hsl { h: 0., s: 0., l };
        }
        let s = d / (1. - (2. * l - 1.).abs()).max(f32::EPSILON);
        let h = if max == r {
            60. * (((g - b) / d) % 6.)
        } else if max == g {
            60. * ((b - r) / d + 2.)
        } else {
            60. * ((r - g) / d + 4.)
        };
        Hsl { h: if h < 0. { h + 360. } else { h }, s: s.clamp(0., 1.), l }
    }

    /// The RGB of the colour (components 0–1).
    pub fn to_rgb(self) -> [f32; 3] {
        let c = (1. - (2. * self.l - 1.).abs()) * self.s;
        let hp = (self.h.rem_euclid(360.)) / 60.;
        let x = c * (1. - (hp % 2. - 1.).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.),
            1 => (x, c, 0.),
            2 => (0., c, x),
            3 => (0., x, c),
            4 => (x, 0., c),
            _ => (c, 0., x),
        };
        let m = self.l - c * 0.5;
        [(r + m).clamp(0., 1.), (g + m).clamp(0., 1.), (b + m).clamp(0., 1.)]
    }
}

/// A colour as `QColor`'s integer HSV: hue 0–359 (-1 for a grey), saturation and value 0–255.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QtHsv {
    pub h: i32,
    pub s: i32,
    pub v: i32,
}

impl QtHsv {
    /// `QColor(r, g, b).getHsv()`: Qt widens each channel to 16 bits (x257), computes in doubles, stores hue as `round(deg*100)` and saturation
    /// as `round(delta/max*65535)`, then `getHsv` truncates (`/100`, `>>8`). A grey has hue -1.
    #[allow(clippy::cast_possible_truncation)]
    pub fn from_rgb8([r, g, b]: [u8; 3]) -> QtHsv {
        let [r, g, b] = [r, g, b].map(|c| f64::from(u16::from(c) * 257) / 65535.);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let v16 = (max * 65535.).round() as i32;
        if delta == 0. {
            return QtHsv { h: -1, s: 0, v: v16 >> 8 };
        }
        let s16 = (delta / max * 65535.).round() as i32;
        let mut h = if r == max {
            (g - b) / delta
        } else if g == max {
            2. + (b - r) / delta
        } else {
            4. + (r - g) / delta
        } * 60.;
        if h < 0. {
            h += 360.;
        }
        let h100 = ((h * 100.).round() as i32) % 36000;
        QtHsv { h: h100 / 100, s: s16 >> 8, v: v16 >> 8 }
    }

    /// `QColor::fromHsv(h, s, v)` read back as 8-bit `red()/green()/blue()` (16-bit result `>> 8`). A hue outside 0–359 counts as 0.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn to_rgb8(self) -> [u8; 3] {
        let s = f64::from(self.s.clamp(0, 255) * 257) / 65535.;
        let v = f64::from(self.v.clamp(0, 255) * 257) / 65535.;
        let h = if (0..360).contains(&self.h) { f64::from(self.h) / 60. } else { 0. };
        let i = h.floor();
        let f = h - i;
        let (p, q, t) = (v * (1. - s), v * (1. - f * s), v * (1. - s * (1. - f)));
        let (r, g, b) = match i as i32 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        [r, g, b].map(|c| ((c * 65535.).round() as u32 >> 8) as u8)
    }
}

/// A colour as Radiant's Select Entity Color dialog has it: hue, saturation and value as whole 0–255 boxes, the hue too (0–255 spans the circle, so a
/// hue box step is 360/255 degrees). Typed H S V give the RGB through `QColor::fromHsvF(h / 255, s / 255, v / 255)`: the hue is kept in hundredths of
/// a degree and the saturation and value in 16 bits, and the 8-bit channel is the 16-bit one `>> 8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hsv255 {
    pub h: i32,
    pub s: i32,
    pub v: i32,
}

impl Hsv255 {
    /// The boxes for an RGB colour: Qt's saturation and value, the hue as `round(degrees * 255 / 360)` (a grey has hue 0).
    pub fn from_rgb8(rgb: [u8; 3]) -> Hsv255 {
        let q = QtHsv::from_rgb8(rgb);
        let [r, g, b] = rgb.map(|c| f64::from(c) / 255.);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let delta = max - min;
        let deg = if q.h < 0 || delta == 0. {
            0.
        } else {
            let h = if r == max {
                (g - b) / delta
            } else if g == max {
                2. + (b - r) / delta
            } else {
                4. + (r - g) / delta
            } * 60.;
            if h < 0. { h + 360. } else { h }
        };
        #[allow(clippy::cast_possible_truncation)]
        let h = ((deg / 360. * 255.).round() as i32).clamp(0, 255);
        Hsv255 { h, s: q.s, v: q.v }
    }

    /// `QColor::fromHsvF(h / 255, s / 255, v / 255)` read back as 8-bit `red()/green()/blue()`. Each box is clamped to 0–255; hue 255 is the full circle, red.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn to_rgb8(self) -> [u8; 3] {
        let hue100 = (f64::from(self.h.clamp(0, 255)) / 255. * 36000.).round();
        let s = f64::from(self.s.clamp(0, 255) * 257) / 65535.;
        let v = f64::from(self.v.clamp(0, 255) * 257) / 65535.;
        let h = if hue100 >= 36000. { 0. } else { hue100 / 6000. };
        let i = h.floor();
        let f = h - i;
        let (p, q, t) = (v * (1. - s), v * (1. - f * s), v * (1. - s * (1. - f)));
        let (r, g, b) = match i as i32 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        [r, g, b].map(|c| ((c * 65535.).round() as u32 >> 8) as u8)
    }
}

/// A 0–1 component as a whole 0–255 channel.
pub fn channel(v: f32) -> u8 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let c = (v.clamp(0., 1.) * 255.).round() as u8;
    c
}

fn rgb8(rgba: [f32; 4]) -> [u8; 3] {
    [channel(rgba[0]), channel(rgba[1]), channel(rgba[2])]
}

/// A number typed into one of the chooser's boxes, read as the box reads numbers (`1,000` too), or `None` for text the box calls not a number.
fn box_number(text: &str) -> Option<f32> {
    #[allow(clippy::cast_possible_truncation)]
    let v = is_number(text).then(|| text.trim().replace(',', "").parse::<f64>().ok()).flatten()? as f32;
    Some(v)
}

/// What the Name box's text says against the colour `now`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum NameText {
    /// Another colour (`now`'s alpha kept).
    New([f32; 4]),
    /// The colour's own name, in any spelling (`#ff8000`, `FF8000`).
    Same,
    /// Not a `#RRGGBB` name.
    Invalid,
}

fn name_colour(text: &str, now: [f32; 4]) -> NameText {
    match parse_hex(text) {
        None => NameText::Invalid,
        Some([r, g, b]) if rgb8([r, g, b, 1.]) == rgb8(now) => NameText::Same,
        Some([r, g, b]) => NameText::New([r, g, b, now[3]]),
    }
}

/// What [`ColorChooser::commit_pending`] says of text that is not a colour.
const NAME_INVALID: &str = "The name must be a colour as #RRGGBB (six hex digits).";

/// What a [`ColorChooser`] tells the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChooserEvent {
    /// The colour changed. `continuous` is true while a slider is dragged (one undo step for the drag), false for a number, the name, a swatch or a
    /// slider's release.
    Change { rgba: [f32; 4], continuous: bool },
    /// "Save Custom Color" was pressed with this colour; the app keeps its custom colours and gives them back with `set_swatches`.
    SaveCustom([f32; 4]),
}

/// What a [`ColorChooser`] in HSL slider mode ([`ColorChooser::set_hsl_mode`]) tells the app besides [`ChooserEvent`]. The chooser's colour does not
/// follow these: the app sets it and gives the positions back with [`ColorChooser::set_hsl_positions`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HslEvent {
    /// A slider moved to this whole position (hue 0..=360, the others 0..=255). `continuous` is true for each move of a press or drag, false for its release.
    Slider { which: ChooserSlider, value: i32, continuous: bool },
    /// The alpha number box was stepped or typed to this value (0..=255).
    AlphaSpin(i32),
}

/// A slider of the chooser in HSL slider mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChooserSlider {
    Hue,
    Saturation,
    Luminance,
    Alpha,
}

impl ChooserSlider {
    const ALL: [ChooserSlider; 4] = [ChooserSlider::Hue, ChooserSlider::Saturation, ChooserSlider::Luminance, ChooserSlider::Alpha];

    /// The largest position: the hue slider is 0..=360 here (as `QSlider(0, 360)`), the rest 0..=255.
    pub fn max(self) -> i32 {
        if self == ChooserSlider::Hue { 360 } else { 255 }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// What a slider's change is, as the app hears it in HSL slider mode: the position rounded and clamped to the slider's range.
fn slider_event(which: ChooserSlider, change: SliderChange) -> HslEvent {
    let (v, continuous) = match change {
        SliderChange::Moved(v) => (v, true),
        SliderChange::Released(v) => (v, false),
    };
    #[allow(clippy::cast_possible_truncation)]
    let value = (v.round() as i32).clamp(0, which.max());
    HslEvent::Slider { which, value, continuous }
}

/// What a mouse does to a swatch: Radiant's swatch event filter (`0x140C1F010`) sets the colour on a press, a release and a move (Qt event types 2, 3 and 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwatchEvent {
    /// `QEvent::MouseButtonPress` (2).
    Press,
    /// `QEvent::MouseButtonRelease` (3).
    Release,
    /// `QEvent::MouseMove` (5): Qt delivers it to a widget with mouse tracking off only while a button is held, so a pointer passing over does nothing.
    Move,
}

impl SwatchEvent {
    /// The swatch event a Qt event type number is, or `None` for any other type (the filter ignores it).
    pub fn from_qt_type(qt: i32) -> Option<SwatchEvent> {
        match qt {
            2 => Some(SwatchEvent::Press),
            3 => Some(SwatchEvent::Release),
            5 => Some(SwatchEvent::Move),
            _ => None,
        }
    }
}

/// A row of swatches with its caption.
#[derive(Clone, Debug, PartialEq)]
pub struct SwatchRow {
    pub label: SharedString,
    pub colors: Vec<[f32; 4]>,
}

/// A colour chooser: hue (0–359), saturation and luminance (0–255) sliders, an alpha slider (0–255) when alpha is shown, R G B (A) as whole numbers
/// 0–255, the colour's name (`#RRGGBB`), the colour beside the one it started from, rows of swatches (a click takes one), and an optional "Save Custom
/// Color" button.
///
/// # Use when
/// A colour is chosen in a dialog or a pane that has room (Radiant's colour dialogs). For a colour property in a form, use `ColorSwatch`.
pub struct ColorChooser {
    id: SharedString,
    rgba: [f32; 4],
    was: [f32; 4],
    hsl: Hsl,
    show_alpha: bool,
    save_button: bool,
    rows: Vec<SwatchRow>,
    numbers: [Entity<ScrubNumber>; 4],
    show_hsv: bool,
    /// Radiant's H S V mode ([`ColorChooser::set_hsv255_mode`]): the sliders and boxes are [`Hsv255`], kept in `h255` (what was typed stays).
    hsv255: bool,
    h255: Hsv255,
    /// Swatches take a press, a release and a move ([`ColorChooser::set_swatch_events`]) rather than a click.
    swatch_events: bool,
    /// Radiant's pane layout ([`ColorChooser::set_pane_layout`]).
    pane_layout: bool,
    /// HSL slider mode: the sliders are the app's (`pos`: hue, saturation, luminance, alpha slider; `alpha_spin`: the alpha box).
    hsl_mode: bool,
    pos: [i32; 4],
    alpha_spin: i32,
    qhsv: QtHsv,
    hsv_numbers: [Entity<ScrubNumber>; 3],
    name: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ChooserEvent> for ColorChooser {}
impl EventEmitter<HslEvent> for ColorChooser {}

impl ColorChooser {
    pub fn new(id: impl Into<SharedString>, rgba: [f32; 4], show_alpha: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let labels = ["R", "G", "B", "A"];
        let numbers = labels.map(|l| {
            cx.new(|cx| {
                let mut n = ScrubNumber::new(l, "0", window, cx);
                n.set_integer(true);
                n.set_bounds(Some(0.), Some(255.), cx);
                n
            })
        });
        let mut subs = Vec::new();
        for (i, n) in numbers.iter().enumerate() {
            subs.push(cx.subscribe_in(n, window, move |this: &mut ColorChooser, _, event: &ScrubEvent, window, cx| {
                let now = if this.hsl_mode && i == 3 { this.alpha_spin as f32 } else { f32::from(channel(this.rgba[i])) };
                let v = match event {
                    ScrubEvent::Step { steps, .. } => now + *steps as f32,
                    ScrubEvent::Commit(t) => match box_number(t) {
                        Some(v) => v,
                        None => return this.sync_fields(window, cx),
                    },
                    ScrubEvent::Cancel => return,
                };
                this.number_edited(i, v, window, cx);
            }));
        }
        let hsv_numbers = [("H", 359.), ("S", 255.), ("V", 255.)].map(|(l, max)| {
            cx.new(|cx| {
                let mut n = ScrubNumber::new(l, "0", window, cx);
                n.set_integer(true);
                n.set_bounds(Some(0.), Some(max), cx);
                n
            })
        });
        for (i, n) in hsv_numbers.iter().enumerate() {
            subs.push(cx.subscribe_in(n, window, move |this: &mut ColorChooser, _, event: &ScrubEvent, window, cx| {
                let now = if this.hsv255 { [this.h255.h, this.h255.s, this.h255.v][i] } else { [this.qhsv.h.max(0), this.qhsv.s, this.qhsv.v][i] };
                let v = match event {
                    ScrubEvent::Step { steps, .. } => now as f32 + *steps as f32,
                    ScrubEvent::Commit(t) => match box_number(t) {
                        Some(v) => v,
                        None => return this.sync_fields(window, cx),
                    },
                    ScrubEvent::Cancel => return,
                };
                this.hsv_edited(i, v.round() as i32, window, cx);
            }));
        }
        let name = cx.new(|cx| text_input("#RRGGBB", window, cx));
        subs.push(cx.subscribe_in(&name, window, |this: &mut ColorChooser, input, event: &TextInputEvent, window, cx| {
            let left = matches!(event, TextInputEvent::Blur);
            if left || matches!(event, TextInputEvent::PressEnter { .. }) {
                let typed = input.read(cx).value().to_string();
                match name_colour(&typed, this.rgba) {
                    NameText::New(rgba) => this.take(rgba, false, true, window, cx),
                    // the colour's own name, perhaps spelt otherwise: shown as the chooser spells it, no change to report
                    NameText::Same => this.sync_fields(window, cx),
                    // Leaving the box puts the colour's name back, as a number box drops a non-number when it loses focus. Enter keeps the text to
                    // be corrected, as a number box keeps a non-number open (and a dialog's OK, which hears the same Enter, says what is wrong).
                    NameText::Invalid if left => this.sync_fields(window, cx),
                    NameText::Invalid => {}
                }
            }
        }));
        let mut me = ColorChooser {
            id: id.into(),
            rgba,
            was: rgba,
            hsl: Hsl::from_rgb([rgba[0], rgba[1], rgba[2]]),
            show_alpha,
            save_button: false,
            rows: Vec::new(),
            numbers,
            show_hsv: false,
            hsv255: false,
            h255: Hsv255::from_rgb8(rgb8(rgba)),
            swatch_events: false,
            pane_layout: false,
            hsl_mode: false,
            pos: [0, 0, 0, 255],
            alpha_spin: 255,
            qhsv: QtHsv::from_rgb8(rgb8(rgba)),
            hsv_numbers,
            name,
            _subs: subs,
        };
        me.sync_fields(window, cx);
        me
    }

    /// The colour now (components 0–1). An app that reads it to accept a dialog calls [`ColorChooser::commit_pending`] first: text still being typed
    /// into a box or the Name is not the colour until Enter or leaving the box takes it.
    pub fn rgba(&self) -> [f32; 4] {
        self.rgba
    }

    /// Takes what is still typed into the Name and the number boxes, as Enter there would, so that a dialog's OK (a click, or Enter heard by the
    /// dialog before the box) accepts the colour the user sees. Each change is reported as Enter reports it ([`ChooserEvent::Change`], or
    /// [`HslEvent::AlphaSpin`]). Text that is not a colour or a number changes nothing: it stays as typed (a number box stays open and marked) and the
    /// `Err` says what is wrong, for the dialog to show while it stays open. Nothing typed is `Ok`.
    pub fn commit_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), SharedString> {
        let hue_max = if self.hsv255 { 255 } else { 359 };
        let boxes: Vec<(Entity<ScrubNumber>, &'static str, i32)> = self
            .numbers
            .iter()
            .cloned()
            .zip(["R", "G", "B", "A"].map(|l| (l, 255)))
            .chain(self.hsv_numbers.iter().cloned().zip([("H", hue_max), ("S", 255), ("V", 255)]))
            .map(|(n, (label, max))| (n, label, max))
            .collect();
        // Everything is checked before anything is taken: a bad box leaves the colour as it was.
        let mut typed = Vec::new();
        for (k, (n, label, max)) in boxes.iter().enumerate() {
            if let Some(text) = n.read(cx).typed_text(cx) {
                let Some(v) = box_number(&text) else {
                    // the box stays open with the text marked, as Enter leaves it
                    let _ = n.update(cx, |n, cx| n.commit_typing(window, cx));
                    return Err(format!("{label} must be a number from 0 to {max}.").into());
                };
                typed.push((k, v));
            }
        }
        let name = if self.pane_layout { NameText::Same } else { name_colour(self.name.read(cx).value().as_ref(), self.rgba) };
        if name == NameText::Invalid {
            return Err(NAME_INVALID.into());
        }
        // The Name first: a box taken after it shows the colour, and the Name is rewritten to match.
        if let NameText::New(rgba) = name {
            self.take(rgba, false, true, window, cx);
        }
        for (k, v) in typed {
            let n = boxes[k].0.clone();
            n.update(cx, |n, cx| n.commit_typing(window, cx))?;
            if k < 4 {
                self.number_edited(k, v, window, cx);
            } else {
                self.hsv_edited(k - 4, v.round() as i32, window, cx);
            }
        }
        Ok(())
    }

    /// Sets the colour (the app's; no event) and makes it the one shown as "was".
    pub fn set_rgba(&mut self, rgba: [f32; 4], window: &mut Window, cx: &mut Context<Self>) {
        self.rgba = rgba;
        self.was = rgba;
        self.hsl = Hsl::from_rgb([rgba[0], rgba[1], rgba[2]]);
        self.qhsv = QtHsv::from_rgb8(rgb8(rgba));
        self.h255 = Hsv255::from_rgb8(rgb8(rgba));
        self.sync_fields(window, cx);
    }

    /// Radiant's Select Entity Color layout: the sliders are Hue, Saturation and Value and the H S V boxes are shown, every one 0–255 (the hue too: see
    /// [`Hsv255`]), in place of the HSL sliders and Qt's 0–359 hue box. A slider or box change gives the RGB through [`Hsv255::to_rgb8`] and reports
    /// [`ChooserEvent::Change`]. Off by default.
    pub fn set_hsv255_mode(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.hsv255 = on;
        self.show_hsv = self.show_hsv || on;
        let max = if on { 255. } else { 359. };
        self.hsv_numbers[0].update(cx, |n, cx| n.set_bounds(Some(0.), Some(max), cx));
        if on {
            self.h255 = Hsv255::from_rgb8(rgb8(self.rgba));
        }
        self.sync_fields(window, cx);
    }

    /// Swatches act as Radiant's swatch event filter (`0x140C1F010`) does: a press, a release and a move over a swatch (with a button held) each set the
    /// colour to the swatch's ([`SwatchEvent`]), where by default a swatch takes a completed click. Off by default.
    pub fn set_swatch_events(&mut self, on: bool, cx: &mut Context<Self>) {
        self.swatch_events = on;
        cx.notify();
    }

    /// Radiant's Vertex Color/Alpha pane layout (`0x140C1D6B0`): only the three sliders, the colour's swatch and the swatch rows. No "was" swatch, no name
    /// field, no alpha slider (the app draws alpha as its own group), no R G B A or H S V boxes and no Save Custom Color button. Off by default.
    pub fn set_pane_layout(&mut self, on: bool, cx: &mut Context<Self>) {
        self.pane_layout = on;
        cx.notify();
    }

    /// The H S V boxes of Radiant's layout now ([`ColorChooser::set_hsv255_mode`]): what was typed, or what the colour gives.
    pub fn hsv255(&self) -> Hsv255 {
        self.h255
    }

    /// Shows Qt's H (0–359), S and V (0–255) number boxes below R G B, as `QColorDialog` has them. Off by default.
    pub fn set_hsv_boxes(&mut self, on: bool, cx: &mut Context<Self>) {
        self.show_hsv = on;
        cx.notify();
    }

    /// HSL slider mode, for an app whose model owns the slider positions (Radiant's Vertex Edit dialog): the hue slider runs 0..=360 and the alpha box is
    /// the alpha spin box. A slider move or a typed alpha is reported as [`HslEvent::Slider`] / [`HslEvent::AlphaSpin`], during a drag too, and
    /// changes neither the colour nor the other sliders; the app answers with [`ColorChooser::set_hsl_positions`]. R G B, the name, the swatches and the
    /// H S V boxes still report [`ChooserEvent::Change`]. Off by default (the sliders then drive the colour themselves).
    pub fn set_hsl_mode(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.hsl_mode = on;
        self.sync_fields(window, cx);
    }

    /// Sets the slider positions (hue 0..=360, saturation, luminance 0..=255) and the alpha slider and alpha box (0..=255), clamped; no event. Used in HSL
    /// slider mode, where the app's model says where the sliders are.
    pub fn set_hsl_positions(&mut self, hsl: [i32; 3], alpha: (i32, i32), window: &mut Window, cx: &mut Context<Self>) {
        for (i, v) in hsl.into_iter().enumerate() {
            self.pos[i] = v.clamp(0, ChooserSlider::ALL[i].max());
        }
        self.pos[3] = alpha.0.clamp(0, 255);
        self.alpha_spin = alpha.1.clamp(0, 255);
        self.sync_fields(window, cx);
    }

    /// The slider positions now in HSL slider mode: hue, saturation, luminance, alpha slider, alpha box.
    pub fn hsl_positions(&self) -> [i32; 5] {
        [self.pos[0], self.pos[1], self.pos[2], self.pos[3], self.alpha_spin]
    }

    /// The colour as `QColor`'s integer HSV (hue -1 for a grey).
    pub fn qt_hsv(&self) -> QtHsv {
        QtHsv::from_rgb8(rgb8(self.rgba))
    }

    /// The swatch rows (Radiant's dialogs: "Default Colors" and "Custom Colors").
    pub fn set_swatches(&mut self, rows: Vec<SwatchRow>, cx: &mut Context<Self>) {
        self.rows = rows;
        cx.notify();
    }

    /// Shows the "Save Custom Color" button.
    pub fn set_save_button(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_button = on;
        cx.notify();
    }

    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (i, n) in self.numbers.iter().enumerate() {
            let v = if self.hsl_mode && i == 3 { self.alpha_spin.to_string() } else { channel(self.rgba[i]).to_string() };
            n.update(cx, |n, cx| {
                if !n.is_typing() {
                    n.set_value(v, window, cx);
                }
            });
        }
        let hsv = if self.hsv255 { [self.h255.h, self.h255.s, self.h255.v] } else { [self.qhsv.h.max(0), self.qhsv.s, self.qhsv.v] };
        for (n, v) in self.hsv_numbers.iter().zip(hsv) {
            n.update(cx, |n, cx| {
                if !n.is_typing() {
                    n.set_value(v.to_string(), window, cx);
                }
            });
        }
        let hex = to_hex(self.rgba);
        self.name.update(cx, |i, cx| i.set_value(hex, window, cx));
        cx.notify();
    }

    /// Takes a colour from a field (`rgb_changed`: the HSL follows it).
    fn take(&mut self, rgba: [f32; 4], continuous: bool, rgb_changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        if rgb_changed {
            let keep_h = self.qhsv.h;
            let keep_h255 = self.h255.h;
            self.qhsv = QtHsv::from_rgb8(rgb8(rgba));
            self.h255 = Hsv255::from_rgb8(rgb8(rgba));
            // A grey keeps the hue the user had in Radiant's boxes too.
            if self.h255.s == 0 {
                self.h255.h = keep_h255;
            }
            // As QColorDialog does, a grey keeps the hue it had.
            if self.qhsv.h < 0 {
                self.qhsv.h = keep_h;
            }
            let keep = self.hsl;
            let mut hsl = Hsl::from_rgb([rgba[0], rgba[1], rgba[2]]);
            // The hue stays where the user put it through greys.
            if hsl.s <= f32::EPSILON {
                hsl.h = keep.h;
            }
            self.hsl = hsl;
        }
        self.rgba = rgba;
        self.sync_fields(window, cx);
        cx.emit(ChooserEvent::Change { rgba, continuous });
    }

    /// An R, G, B or A box was stepped or typed to `v`: the channel takes it (0–255, rounded). In HSL slider mode the alpha box is the app's: it hears
    /// the number and gives the positions back.
    fn number_edited(&mut self, i: usize, v: f32, window: &mut Window, cx: &mut Context<Self>) {
        if self.hsl_mode && i == 3 {
            #[allow(clippy::cast_possible_truncation)]
            let v = (v.round() as i32).clamp(0, 255);
            self.alpha_spin = v;
            self.sync_fields(window, cx);
            cx.emit(HslEvent::AlphaSpin(v));
            return;
        }
        let mut rgba = self.rgba;
        rgba[i] = (v.clamp(0., 255.).round()) / 255.;
        self.take(rgba, false, true, window, cx);
    }

    /// An H, S or V box was edited: the RGB follows through Qt's `fromHsv`.
    fn hsv_edited(&mut self, which: usize, v: i32, window: &mut Window, cx: &mut Context<Self>) {
        if self.hsv255 {
            let mut q = self.h255;
            match which {
                0 => q.h = v.clamp(0, 255),
                1 => q.s = v.clamp(0, 255),
                _ => q.v = v.clamp(0, 255),
            }
            self.take_hsv255(q, false, window, cx);
            return;
        }
        let mut q = self.qhsv;
        q.h = q.h.max(0);
        match which {
            0 => q.h = v.clamp(0, 359),
            1 => q.s = v.clamp(0, 255),
            _ => q.v = v.clamp(0, 255),
        }
        let [r, g, b] = q.to_rgb8().map(|c| f32::from(c) / 255.);
        self.take([r, g, b, self.rgba[3]], false, true, window, cx);
        // The boxes keep what was typed (the round trip can land a step off).
        self.qhsv = q;
        self.sync_fields(window, cx);
    }

    /// Takes H S V boxes as the colour: the RGB follows through [`Hsv255::to_rgb8`], and the boxes keep what was given (the round trip can land a step off).
    fn take_hsv255(&mut self, q: Hsv255, continuous: bool, window: &mut Window, cx: &mut Context<Self>) {
        let [r, g, b] = q.to_rgb8().map(|c| f32::from(c) / 255.);
        self.take([r, g, b, self.rgba[3]], continuous, true, window, cx);
        self.h255 = q;
        self.sync_fields(window, cx);
    }

    /// A mouse event on a swatch: it sets the colour to the swatch's, as Radiant's filter does for a press, a release and a move. The colour is only
    /// reported when it is not already the swatch's (the press that set it is the change; the moves and the release that follow set the same colour).
    fn swatch_touched(&mut self, rgba: [f32; 4], event: SwatchEvent, button_held: bool, window: &mut Window, cx: &mut Context<Self>) {
        let moving_free = event == SwatchEvent::Move && !button_held;
        if moving_free || (event != SwatchEvent::Press && self.rgba == rgba) {
            return;
        }
        self.take(rgba, false, true, window, cx);
    }

    fn slid(&mut self, which: usize, change: SliderChange, window: &mut Window, cx: &mut Context<Self>) {
        if self.hsv255 && which < 3 {
            let (v, continuous) = match change {
                SliderChange::Moved(v) => (v, true),
                SliderChange::Released(v) => (v, false),
            };
            #[allow(clippy::cast_possible_truncation)]
            let v = (v.round() as i32).clamp(0, 255);
            let mut q = self.h255;
            match which {
                0 => q.h = v,
                1 => q.s = v,
                _ => q.v = v,
            }
            self.take_hsv255(q, continuous, window, cx);
            return;
        }
        if self.hsl_mode {
            let event = slider_event(ChooserSlider::ALL[which], change);
            if let HslEvent::Slider { which, value, .. } = event {
                // the slider follows the pointer until the app answers
                self.pos[which.index()] = value;
                if which == ChooserSlider::Alpha {
                    self.alpha_spin = value;
                }
            }
            self.sync_fields(window, cx);
            cx.emit(event);
            return;
        }
        let (v, continuous) = match change {
            SliderChange::Moved(v) => (v, true),
            SliderChange::Released(v) => (v, false),
        };
        let mut hsl = self.hsl;
        let mut a = self.rgba[3];
        match which {
            0 => hsl.h = v.clamp(0., 359.),
            1 => hsl.s = v.clamp(0., 255.) / 255.,
            2 => hsl.l = v.clamp(0., 255.) / 255.,
            _ => a = v.clamp(0., 255.).round() / 255.,
        }
        self.hsl = hsl;
        let [r, g, b] = hsl.to_rgb();
        self.qhsv = QtHsv::from_rgb8(rgb8([r, g, b, a]));
        self.take([r, g, b, a], continuous, false, window, cx);
    }
}

fn fill(rgba: [f32; 4]) -> gpui_kit::Hsla {
    gpui_kit::Rgba { r: rgba[0], g: rgba[1], b: rgba[2], a: rgba[3].clamp(0., 1.) }.into()
}

impl Render for ColorChooser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let me = cx.entity();
        let slider = |which: usize, label: &'static str, max: f32, value: f32| {
            let me = me.clone();
            hstack()
                .gap(Space::S2)
                .child(div().w(px(72.)).child(text(Text::Caption, label).fg(Fg::Muted)))
                .child(div().flex_1().child(Slider::new(SharedString::from(format!("chooser-{label}")), label, 0., max, 1., value).on_change(
                    move |c, window, cx| {
                        me.update(cx, |this, cx| this.slid(which, c, window, cx));
                    },
                )))
        };
        let events = self.swatch_events;
        let swatch = |id: String, rgba: [f32; 4], big: bool| {
            let me = me.clone();
            let size = if big { 40. } else { 20. };
            let base = div()
                .id(SharedString::from(id))
                .w(px(size))
                .h(px(size))
                .rounded(Radius::Sm.px())
                .border_1()
                .border_color(p.border_strong.hsla())
                .bg(fill(rgba))
                .cursor_pointer();
            if !events {
                return base
                    .on_click(move |_, window, cx| {
                        me.update(cx, |this, cx| this.take(rgba, false, true, window, cx));
                    })
                    .into_any_element();
            }
            base.on_mouse_down(MouseButton::Left, {
                let me = me.clone();
                move |_, window, cx| me.update(cx, |this, cx| this.swatch_touched(rgba, SwatchEvent::Press, true, window, cx))
            })
            .on_mouse_up(MouseButton::Left, {
                let me = me.clone();
                move |_, window, cx| me.update(cx, |this, cx| this.swatch_touched(rgba, SwatchEvent::Release, false, window, cx))
            })
            .on_mouse_move(move |e, window, cx| {
                me.update(cx, |this, cx| this.swatch_touched(rgba, SwatchEvent::Move, e.pressed_button.is_some(), window, cx));
            })
            .into_any_element()
        };
        let id = self.id.clone();
        let pane = self.pane_layout;
        let current = div().w(px(40.)).h(px(40.)).rounded(Radius::Sm.px()).border_1().border_color(p.border_strong.hsla()).bg(fill(self.rgba));
        let mut col = vstack().gap(Space::S2);
        if !pane {
            col = col.child(
                hstack()
                    .gap(Space::S2)
                    .child(swatch(format!("{id}-was"), self.was, true))
                    .child(current)
                    .child(div().flex_1().child(TextField::new(&self.name))),
            );
        }
        col = col
            .child(if self.hsv255 { slider(0, "Hue", 255., self.h255.h as f32) } else if self.hsl_mode { slider(0, "Hue", 360., self.pos[0] as f32) } else { slider(0, "Hue", 359., self.hsl.h.round()) })
            .child(if self.hsv255 { slider(1, "Saturation", 255., self.h255.s as f32) } else if self.hsl_mode { slider(1, "Saturation", 255., self.pos[1] as f32) } else { slider(1, "Saturation", 255., (self.hsl.s * 255.).round()) })
            .child(if self.hsv255 { slider(2, "Value", 255., self.h255.v as f32) } else if self.hsl_mode { slider(2, "Luminance", 255., self.pos[2] as f32) } else { slider(2, "Luminance", 255., (self.hsl.l * 255.).round()) });
        if pane {
            // the colour beside the sliders, as Radiant's swatch sits at their right
            col = col.child(div().id(SharedString::from(format!("{id}-current"))).w(px(40.)).h(px(40.)).rounded(Radius::Sm.px()).border_1().border_color(p.border_strong.hsla()).bg(fill(self.rgba)));
        }
        if self.show_alpha && !pane {
            let alpha = if self.hsl_mode { self.pos[3] as f32 } else { f32::from(channel(self.rgba[3])) };
            col = col.child(slider(3, "Alpha", 255., alpha));
        }
        let shown = if self.show_alpha { 4 } else { 3 };
        if !pane {
            col = col.child(hstack().gap(Space::S1).children(self.numbers.iter().take(shown).cloned()));
        }
        if self.show_hsv && !pane {
            col = col.child(hstack().gap(Space::S1).children(self.hsv_numbers.iter().cloned()));
        }
        for (r, row) in self.rows.iter().enumerate() {
            col = col.child(text(Text::Caption, row.label.clone()).fg(Fg::Muted)).child(
                hstack().gap(Space::S1).children(row.colors.iter().enumerate().map(|(i, c)| swatch(format!("{id}-swatch-{r}-{i}"), *c, false))),
            );
        }
        if self.save_button && !pane {
            let me = me.clone();
            col = col.child(crate::button::Button::new(SharedString::from(format!("{id}-save")), "Save Custom Color").on_click(move |_, window, cx| {
                // what is still typed is the colour saved; text that is not a colour saves nothing and stays to be corrected
                me.update(cx, |this, cx| {
                    if this.commit_pending(window, cx).is_ok() {
                        cx.emit(ChooserEvent::SaveCustom(this.rgba));
                    }
                });
            }));
        }
        col
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn slider_events_carry_the_whole_position_and_whether_the_drag_goes_on() {
        let hue = |value, continuous| HslEvent::Slider { which: ChooserSlider::Hue, value, continuous };
        assert_eq!(slider_event(ChooserSlider::Hue, SliderChange::Moved(359.6)), hue(360, true));
        assert_eq!(slider_event(ChooserSlider::Hue, SliderChange::Moved(400.)), hue(360, true), "hue runs to 360");
        assert_eq!(
            slider_event(ChooserSlider::Luminance, SliderChange::Released(300.)),
            HslEvent::Slider { which: ChooserSlider::Luminance, value: 255, continuous: false },
            "the others stop at 255"
        );
        assert_eq!(
            slider_event(ChooserSlider::Alpha, SliderChange::Moved(-3.)),
            HslEvent::Slider { which: ChooserSlider::Alpha, value: 0, continuous: true }
        );
    }

    /// Everything the chooser says, as text-free events: the colour ones and the slider ones.
    #[derive(Debug, PartialEq)]
    enum Said {
        Chooser(ChooserEvent),
        Hsl(HslEvent),
    }

    fn heard(chooser: &Entity<ColorChooser>, cx: &mut gpui_kit::TestAppContext) -> (Rc<RefCell<Vec<Said>>>, [Subscription; 2]) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let (a, b) = (log.clone(), log.clone());
        let subs = cx.update(|cx| {
            [
                cx.subscribe(chooser, move |_, e: &ChooserEvent, _| a.borrow_mut().push(Said::Chooser(*e))),
                cx.subscribe(chooser, move |_, e: &HslEvent, _| b.borrow_mut().push(Said::Hsl(*e))),
            ]
        });
        (log, subs)
    }

    #[gpui_kit::test]
    fn hsl_mode_reports_slider_moves_during_the_drag_and_keeps_the_colour(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let start = [0.5, 0., 0., 1.];
        let window = cx.add_window(|window, cx| {
            let mut c = ColorChooser::new("t", start, true, window, cx);
            c.set_hsl_mode(true, window, cx);
            c
        });
        let chooser = window.root(cx).expect("root");
        let (log, _subs) = heard(&chooser, cx);
        window
            .update(cx, |c, window, cx| {
                c.slid(0, SliderChange::Moved(200.), window, cx);
                c.slid(0, SliderChange::Moved(210.), window, cx);
                c.slid(0, SliderChange::Released(210.), window, cx);
                c.slid(3, SliderChange::Moved(40.), window, cx);
                assert_eq!(c.rgba(), start, "the app sets the colour, not the chooser");
                assert_eq!(c.hsl_positions(), [210, 0, 0, 40, 40], "the slider follows the pointer, the alpha box with the alpha slider");
            })
            .expect("window");
        let hue = |value, continuous| HslEvent::Slider { which: ChooserSlider::Hue, value, continuous };
        assert_eq!(
            *log.borrow(),
            vec![
                Said::Hsl(hue(200, true)),
                Said::Hsl(hue(210, true)),
                Said::Hsl(hue(210, false)),
                Said::Hsl(HslEvent::Slider { which: ChooserSlider::Alpha, value: 40, continuous: true })
            ]
        );
    }

    #[gpui_kit::test]
    fn hsl_mode_takes_positions_back_and_the_alpha_box_reports_itself(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| {
            let mut c = ColorChooser::new("t", [1., 0., 0., 1.], true, window, cx);
            c.set_hsl_mode(true, window, cx);
            c
        });
        let chooser = window.root(cx).expect("root");
        let (log, _subs) = heard(&chooser, cx);
        window
            .update(cx, |c, window, cx| {
                c.set_hsl_positions([361, 128, -4], (255, 17), window, cx);
                assert_eq!(c.hsl_positions(), [360, 128, 0, 255, 17], "clamped, no event");
                let alpha_box = c.numbers[3].clone();
                alpha_box.update(cx, |_, cx| cx.emit(ScrubEvent::Commit("300".into())));
            })
            .expect("window");
        assert_eq!(*log.borrow(), vec![Said::Hsl(HslEvent::AlphaSpin(255))], "typed alpha is clamped and reported, not folded into a colour");
        window.update(cx, |c, _, _| assert_eq!(c.hsl_positions()[4], 255)).expect("window");
    }

    #[gpui_kit::test]
    fn the_pane_layout_is_off_until_asked_for_and_keeps_the_colour(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| ColorChooser::new("t", [1., 0., 0., 1.], true, window, cx));
        window
            .update(cx, |c, _, cx| {
                assert!(!c.pane_layout);
                c.set_pane_layout(true, cx);
                assert!(c.pane_layout);
                assert_eq!(c.rgba(), [1., 0., 0., 1.], "a layout choice does not touch the colour");
            })
            .expect("window");
    }

    #[gpui_kit::test]
    fn without_hsl_mode_a_slider_still_drives_the_colour(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| ColorChooser::new("t", [1., 0., 0., 1.], true, window, cx));
        let chooser = window.root(cx).expect("root");
        let (log, _subs) = heard(&chooser, cx);
        window.update(cx, |c, window, cx| c.slid(0, SliderChange::Moved(120.), window, cx)).expect("window");
        assert!(matches!(log.borrow()[..], [Said::Chooser(ChooserEvent::Change { continuous: true, .. })]), "{:?}", log.borrow());
    }

    /// Radiant's Select Entity Color boxes recorded with rdh (rec726h): H S V typed (every box 0..255, the hue too), R G B read.
    #[test]
    fn hsv255_matches_the_recorded_radiant_boxes() {
        let recorded: [([i32; 3], [u8; 3]); 4] = [
            ([100, 100, 100], [61, 100, 74]),
            ([10, 200, 30], [30, 12, 6]),
            ([0, 0, 255], [255, 255, 255]),
            ([255, 128, 0], [0, 0, 0]),
        ];
        for ([h, s, v], rgb) in recorded {
            assert_eq!(Hsv255 { h, s, v }.to_rgb8(), rgb, "H={h} S={s} V={v}");
        }
        assert_eq!(Hsv255 { h: 255, s: 255, v: 255 }.to_rgb8(), [255, 0, 0], "hue 255 is the full circle");
        assert_eq!(Hsv255::from_rgb8([255, 255, 255]), Hsv255 { h: 0, s: 0, v: 255 }, "the opening boxes of a white light");
    }

    #[gpui_kit::test]
    fn hsv255_mode_drives_the_colour_from_boxes_and_sliders_in_0_to_255(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| {
            let mut c = ColorChooser::new("t", [1., 1., 1., 1.], false, window, cx);
            c.set_hsv255_mode(true, window, cx);
            c
        });
        let chooser = window.root(cx).expect("root");
        let (log, _subs) = heard(&chooser, cx);
        window
            .update(cx, |c, window, cx| {
                assert_eq!(c.hsv255(), Hsv255 { h: 0, s: 0, v: 255 });
                c.slid(0, SliderChange::Moved(255.), window, cx);
                assert_eq!(c.hsv255().h, 255, "the hue slider runs to 255, not 359");
                c.slid(0, SliderChange::Moved(400.), window, cx);
                assert_eq!(c.hsv255().h, 255);
                c.hsv_edited(0, 100, window, cx);
                c.hsv_edited(1, 100, window, cx);
                c.hsv_edited(2, 100, window, cx);
                assert_eq!(c.hsv255(), Hsv255 { h: 100, s: 100, v: 100 });
                let [r, g, b, _] = c.rgba();
                assert_eq!([r, g, b].map(channel), [61, 100, 74]);
            })
            .expect("window");
        assert!(log.borrow().iter().all(|e| matches!(e, Said::Chooser(ChooserEvent::Change { .. }))), "{:?}", log.borrow());
    }

    fn hsv255_chooser(cx: &mut gpui_kit::TestAppContext, start: [f32; 4]) -> gpui_kit::WindowHandle<ColorChooser> {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        cx.add_window(|window, cx| {
            let mut c = ColorChooser::new("t", start, false, window, cx);
            c.set_hsv255_mode(true, window, cx);
            c
        })
    }

    /// Lidar's Select Entity Color: `#ff8000` typed into the Name and Set clicked (or Enter, which the dialog hears before the box) left the lamp white,
    /// because the Name is only taken on Enter or blur, which reach the chooser after the dialog has read `rgba`. `commit_pending` takes it at once.
    /// Breaks if: typed Name text is not the colour after `commit_pending`, the change is not reported, or the boxes do not follow.
    #[gpui_kit::test]
    fn commit_pending_takes_a_name_still_being_typed(cx: &mut gpui_kit::TestAppContext) {
        let window = hsv255_chooser(cx, [1., 1., 1., 1.]);
        let chooser = window.root(cx).expect("root");
        let (log, _subs) = heard(&chooser, cx);
        window
            .update(cx, |c, window, cx| {
                c.name.update(cx, |i, cx| i.set_value("#ff8000", window, cx));
                assert_eq!(c.rgba(), [1., 1., 1., 1.], "typing alone is not the colour");
                assert_eq!(c.commit_pending(window, cx), Ok(()));
                let [r, g, b, a] = c.rgba();
                assert_eq!(([r, g, b].map(channel), a), ([255, 128, 0], 1.));
                assert_eq!(c.hsv255(), Hsv255::from_rgb8([255, 128, 0]), "the boxes follow the name");
                assert_eq!(c.name.read(cx).value().to_string(), "#FF8000", "the name is shown as the chooser spells it");
                assert_eq!(c.commit_pending(window, cx), Ok(()), "nothing left to take");
            })
            .expect("window");
        cx.run_until_parked();
        assert!(matches!(log.borrow()[..], [Said::Chooser(ChooserEvent::Change { continuous: false, .. })]), "one change: {:?}", log.borrow());
    }

    /// A number box still open with a number typed is taken as Enter takes it; a box or a Name that is not a number or a colour changes nothing, stays as
    /// typed and says why. Breaks if: a typed box is lost, a bad box or name changes the colour or is wiped, or the error does not name the field.
    #[gpui_kit::test]
    fn commit_pending_takes_typed_boxes_and_refuses_bad_text_keeping_it(cx: &mut gpui_kit::TestAppContext) {
        let window = hsv255_chooser(cx, [1., 1., 1., 1.]);
        window
            .update(cx, |c, window, cx| {
                let g = c.numbers[1].clone();
                g.update(cx, |n, cx| n.begin_typing(Some("64"), window, cx));
                assert_eq!(c.commit_pending(window, cx), Ok(()));
                assert_eq!(c.rgba().map(channel), [255, 64, 255, 255]);
                assert!(!g.read(cx).is_typing(), "the box is closed on its new number");
                assert_eq!(g.read(cx).value().to_string(), "64");

                let v = c.hsv_numbers[2].clone();
                v.update(cx, |n, cx| n.begin_typing(Some("12x"), window, cx));
                assert_eq!(c.commit_pending(window, cx), Err("V must be a number from 0 to 255.".into()));
                assert!(v.read(cx).is_typing(), "a bad box stays open to be corrected");
                assert_eq!(c.rgba().map(channel), [255, 64, 255, 255], "and changes nothing");
                v.update(cx, |n, cx| n.discard_typing(window, cx));

                c.name.update(cx, |i, cx| i.set_value("#ff80zz", window, cx));
                assert_eq!(c.commit_pending(window, cx), Err(NAME_INVALID.into()));
                assert_eq!(c.name.read(cx).value().to_string(), "#ff80zz", "the bad name stays as typed");
                assert_eq!(c.rgba().map(channel), [255, 64, 255, 255]);
            })
            .expect("window");
    }

    /// The Name box's own Enter and blur: a colour is taken either way; text that is not one stays on Enter (as a number box keeps a non-number open, and
    /// as a dialog's OK refuses it) and is put back when the box is left (as a number box drops a non-number on blur). Retyping the colour's own name
    /// reports no change. Breaks if: Enter wipes bad text, blur keeps it, or an unchanged name sends a change.
    #[gpui_kit::test]
    fn the_name_keeps_bad_text_on_enter_and_restores_the_colour_on_blur(cx: &mut gpui_kit::TestAppContext) {
        let window = hsv255_chooser(cx, [1., 1., 1., 1.]);
        let chooser = window.root(cx).expect("root");
        let (log, _subs) = heard(&chooser, cx);
        let name = window.update(cx, |c, _, _| c.name.clone()).expect("window");
        let say = |text: &'static str, event: TextInputEvent, cx: &mut gpui_kit::TestAppContext| {
            window
                .update(cx, |_, window, cx| {
                    name.update(cx, |i, cx| {
                        i.set_value(text, window, cx);
                        cx.emit(event);
                    });
                })
                .expect("window");
            cx.run_until_parked();
        };
        let enter = || TextInputEvent::PressEnter { secondary: false, shift: false };
        say("#ff80zz", enter(), cx);
        assert_eq!(name.read_with(cx, |i, _| i.value().to_string()), "#ff80zz", "Enter keeps bad text");
        say("#ff80zz", TextInputEvent::Blur, cx);
        assert_eq!(name.read_with(cx, |i, _| i.value().to_string()), "#FFFFFF", "leaving the box puts the colour's name back");
        say("#ffffff", enter(), cx);
        assert!(log.borrow().is_empty(), "the colour's own name is no change: {:?}", log.borrow());
        say("#ff8000", enter(), cx);
        assert_eq!(chooser.read_with(cx, |c, _| c.rgba().map(channel)), [255, 128, 0, 255]);
        assert_eq!(log.borrow().len(), 1, "{:?}", log.borrow());
    }

    #[test]
    fn swatch_events_are_the_three_qt_types_the_radiant_filter_takes() {
        assert_eq!(SwatchEvent::from_qt_type(2), Some(SwatchEvent::Press));
        assert_eq!(SwatchEvent::from_qt_type(3), Some(SwatchEvent::Release));
        assert_eq!(SwatchEvent::from_qt_type(5), Some(SwatchEvent::Move));
        for other in [0, 1, 4, 6, 10, 110] {
            assert_eq!(SwatchEvent::from_qt_type(other), None, "type {other}");
        }
    }

    #[gpui_kit::test]
    fn a_press_a_drag_over_and_a_release_each_take_the_swatch_colour(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| ColorChooser::new("t", [0., 0., 0., 1.], false, window, cx));
        let chooser = window.root(cx).expect("root");
        let (log, _subs) = heard(&chooser, cx);
        let (red, blue) = ([1., 0., 0., 1.], [0., 0., 1., 1.]);
        window
            .update(cx, |c, window, cx| {
                c.swatch_touched(red, SwatchEvent::Move, false, window, cx);
                assert_eq!(c.rgba(), [0., 0., 0., 1.], "a pointer passing over with no button held does nothing");
                c.swatch_touched(red, SwatchEvent::Press, true, window, cx);
                assert_eq!(c.rgba(), red, "a press");
                c.swatch_touched(blue, SwatchEvent::Move, true, window, cx);
                assert_eq!(c.rgba(), blue, "a move with the button held, onto another swatch");
                c.swatch_touched(red, SwatchEvent::Release, false, window, cx);
                assert_eq!(c.rgba(), red, "a release over a swatch");
            })
            .expect("window");
        assert_eq!(log.borrow().len(), 3, "the press, the move onto blue and the release over red each changed the colour: {:?}", log.borrow());
    }

    #[test]
    fn hsl_round_trips_the_primaries_and_greys() {
        for rgb in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [1., 1., 0.], [0.5, 0.5, 0.5], [0.2, 0.4, 0.6]] {
            let back = Hsl::from_rgb(rgb).to_rgb();
            for k in 0..3 {
                assert!((back[k] - rgb[k]).abs() < 1e-4, "{rgb:?} -> {back:?}");
            }
        }
        let red = Hsl::from_rgb([1., 0., 0.]);
        assert_eq!((red.h, red.s, red.l), (0., 1., 0.5));
        assert_eq!(Hsl::from_rgb([0.5, 0.5, 0.5]).s, 0.);
        assert_eq!(channel(0.5), 128);
        assert_eq!(channel(2.), 255);
    }

    // Worked by hand from QColor::toHsv: sat16 = round(delta/max*65535) >> 8, hue = round(deg*100) / 100, value = max.
    #[test]
    fn qt_hsv_matches_qcolor() {
        let cases: [([u8; 3], [i32; 3]); 7] = [
            ([255, 0, 0], [0, 255, 255]),
            ([0, 255, 0], [120, 255, 255]),
            ([0, 0, 255], [240, 255, 255]),
            ([128, 128, 128], [-1, 0, 128]),
            ([0, 0, 0], [-1, 0, 0]),
            ([255, 255, 255], [-1, 0, 255]),
            // 100,150,200: delta/max = 0.5 -> 32768 >> 8 = 128; hue = (4 + (100-150)/100) * 60 = 210.
            ([100, 150, 200], [210, 128, 200]),
        ];
        for (rgb, [h, s, v]) in cases {
            assert_eq!(QtHsv::from_rgb8(rgb), QtHsv { h, s, v }, "{rgb:?}");
        }
        // 255,128,0: hue = 128/255*60 = 30.1176 -> 30; sat 255.
        assert_eq!(QtHsv::from_rgb8([255, 128, 0]), QtHsv { h: 30, s: 255, v: 255 });
    }

    #[test]
    fn qt_hsv_to_rgb_matches_from_hsv() {
        assert_eq!(QtHsv { h: 0, s: 255, v: 255 }.to_rgb8(), [255, 0, 0]);
        assert_eq!(QtHsv { h: 120, s: 255, v: 255 }.to_rgb8(), [0, 255, 0]);
        assert_eq!(QtHsv { h: 240, s: 255, v: 128 }.to_rgb8(), [0, 0, 128]);
        assert_eq!(QtHsv { h: 77, s: 0, v: 99 }.to_rgb8(), [99, 99, 99]);
        for rgb in [[255, 0, 0], [10, 20, 30], [200, 100, 50]] {
            let back = QtHsv::from_rgb8(rgb).to_rgb8();
            for k in 0..3 {
                assert!((i32::from(back[k]) - i32::from(rgb[k])).abs() <= 3, "{rgb:?} -> {back:?}");
            }
        }
    }
}
