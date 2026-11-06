//! `ColorChooser`: a colour picked with hue / saturation / luminance sliders, an alpha slider, exact R G B A numbers, a `#RRGGBB` name, and rows of swatches.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use super::color::{parse_hex, to_hex};
use super::scrub::{ScrubEvent, ScrubNumber};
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

/// A 0–1 component as a whole 0–255 channel.
pub fn channel(v: f32) -> u8 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let c = (v.clamp(0., 1.) * 255.).round() as u8;
    c
}

fn rgb8(rgba: [f32; 4]) -> [u8; 3] {
    [channel(rgba[0]), channel(rgba[1]), channel(rgba[2])]
}

/// What a [`ColorChooser`] tells the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChooserEvent {
    /// The colour changed. `continuous` is true while a slider is dragged (one undo step for the drag), false for a number, the name, a swatch or a
    /// slider's release.
    Change { rgba: [f32; 4], continuous: bool },
    /// "Save Custom Color" was pressed with this colour; the app keeps its custom colours and gives them back with `set_swatches`.
    SaveCustom([f32; 4]),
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
    qhsv: QtHsv,
    hsv_numbers: [Entity<ScrubNumber>; 3],
    name: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ChooserEvent> for ColorChooser {}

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
                let now = f32::from(channel(this.rgba[i]));
                let v = match event {
                    ScrubEvent::Step { steps, .. } => now + *steps as f32,
                    ScrubEvent::Commit(t) => match t.trim().parse::<f32>() {
                        Ok(v) => v,
                        Err(_) => return this.sync_fields(window, cx),
                    },
                    ScrubEvent::Cancel => return,
                };
                let mut rgba = this.rgba;
                rgba[i] = (v.clamp(0., 255.).round()) / 255.;
                this.take(rgba, false, true, window, cx);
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
                let now = [this.qhsv.h.max(0), this.qhsv.s, this.qhsv.v][i];
                let v = match event {
                    ScrubEvent::Step { steps, .. } => now as f32 + *steps as f32,
                    ScrubEvent::Commit(t) => match t.trim().parse::<f32>() {
                        Ok(v) => v,
                        Err(_) => return this.sync_fields(window, cx),
                    },
                    ScrubEvent::Cancel => return,
                };
                this.hsv_edited(i, v.round() as i32, window, cx);
            }));
        }
        let name = cx.new(|cx| text_input("#RRGGBB", window, cx));
        subs.push(cx.subscribe_in(&name, window, |this: &mut ColorChooser, input, event: &TextInputEvent, window, cx| {
            if matches!(event, TextInputEvent::PressEnter { .. } | TextInputEvent::Blur) {
                let typed = input.read(cx).value().to_string();
                match parse_hex(&typed) {
                    Some([r, g, b]) => this.take([r, g, b, this.rgba[3]], false, true, window, cx),
                    None => this.sync_fields(window, cx),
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
            qhsv: QtHsv::from_rgb8(rgb8(rgba)),
            hsv_numbers,
            name,
            _subs: subs,
        };
        me.sync_fields(window, cx);
        me
    }

    /// The colour now (components 0–1).
    pub fn rgba(&self) -> [f32; 4] {
        self.rgba
    }

    /// Sets the colour (the app's; no event) and makes it the one shown as "was".
    pub fn set_rgba(&mut self, rgba: [f32; 4], window: &mut Window, cx: &mut Context<Self>) {
        self.rgba = rgba;
        self.was = rgba;
        self.hsl = Hsl::from_rgb([rgba[0], rgba[1], rgba[2]]);
        self.qhsv = QtHsv::from_rgb8(rgb8(rgba));
        self.sync_fields(window, cx);
    }

    /// Shows Qt's H (0–359), S and V (0–255) number boxes below R G B, as `QColorDialog` has them. Off by default.
    pub fn set_hsv_boxes(&mut self, on: bool, cx: &mut Context<Self>) {
        self.show_hsv = on;
        cx.notify();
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
            let v = channel(self.rgba[i]).to_string();
            n.update(cx, |n, cx| {
                if !n.is_typing() {
                    n.set_value(v, window, cx);
                }
            });
        }
        let hsv = [self.qhsv.h.max(0), self.qhsv.s, self.qhsv.v];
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
            self.qhsv = QtHsv::from_rgb8(rgb8(rgba));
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

    /// An H, S or V box was edited: the RGB follows through Qt's `fromHsv`.
    fn hsv_edited(&mut self, which: usize, v: i32, window: &mut Window, cx: &mut Context<Self>) {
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

    fn slid(&mut self, which: usize, change: SliderChange, window: &mut Window, cx: &mut Context<Self>) {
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
        let swatch = |id: String, rgba: [f32; 4], big: bool| {
            let me = me.clone();
            let size = if big { 40. } else { 20. };
            div()
                .id(SharedString::from(id))
                .w(px(size))
                .h(px(size))
                .rounded(Radius::Sm.px())
                .border_1()
                .border_color(p.border_strong.hsla())
                .bg(fill(rgba))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    me.update(cx, |this, cx| this.take(rgba, false, true, window, cx));
                })
        };
        let id = self.id.clone();
        let mut col = vstack()
            .gap(Space::S2)
            .child(
                hstack()
                    .gap(Space::S2)
                    .child(swatch(format!("{id}-was"), self.was, true))
                    .child(div().w(px(40.)).h(px(40.)).rounded(Radius::Sm.px()).border_1().border_color(p.border_strong.hsla()).bg(fill(self.rgba)))
                    .child(div().flex_1().child(TextField::new(&self.name))),
            )
            .child(slider(0, "Hue", 359., self.hsl.h.round()))
            .child(slider(1, "Saturation", 255., (self.hsl.s * 255.).round()))
            .child(slider(2, "Luminance", 255., (self.hsl.l * 255.).round()));
        if self.show_alpha {
            col = col.child(slider(3, "Alpha", 255., f32::from(channel(self.rgba[3]))));
        }
        let shown = if self.show_alpha { 4 } else { 3 };
        col = col.child(hstack().gap(Space::S1).children(self.numbers.iter().take(shown).cloned()));
        if self.show_hsv {
            col = col.child(hstack().gap(Space::S1).children(self.hsv_numbers.iter().cloned()));
        }
        for (r, row) in self.rows.iter().enumerate() {
            col = col.child(text(Text::Caption, row.label.clone()).fg(Fg::Muted)).child(
                hstack().gap(Space::S1).children(row.colors.iter().enumerate().map(|(i, c)| swatch(format!("{id}-swatch-{r}-{i}"), *c, false))),
            );
        }
        if self.save_button {
            let me = me.clone();
            col = col.child(crate::button::Button::new(SharedString::from(format!("{id}-save")), "Save Custom Color").on_click(move |_, _, cx| {
                me.update(cx, |this, cx| cx.emit(ChooserEvent::SaveCustom(this.rgba)));
            }));
        }
        col
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
