//! `LoaderCanvas`: what a preview draws where its picture will be while it loads and there is nothing to draw it with
//! yet (no 3D viewport, or an image that is still decoding). It is the 2D twin of the app's own 3D loader, the same
//! numbers on the same clock, so a load that starts here and ends in a viewport is one animation.
//!
//! Two motifs ([`LoaderMotif`]): the empty viewport's quiet background (a deep vignette, a soft diagonal mist in the
//! lighting's and the theme's colours, a plane of round dots and a sparse constellation of softly glowing nodes joined
//! by hairlines, drifting at their own depths); and a faint field of dithered texels that shimmers over whatever is
//! under it (an image's checkerboard). Both take a time from the app and draw that moment, so the app decides whether
//! they move. Neither ever wipes: the loader comes and goes by its intensity alone.

use std::f32::consts::TAU;

use gpui_kit::{
    App, BorderStyle, Bounds, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder, Pixels, RenderOnce, Rgba, Styled as _, Window, canvas, div,
    fill, point, px, quad, size, transparent_black,
};

use crate::theme::Theme;

/// What a [`LoaderCanvas`] draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoaderMotif {
    /// The empty viewport's background: vignette, mist, a dot plane and a drifting constellation.
    #[default]
    Constellation,
    /// 8 px texels switched on and off against a 4×4 Bayer matrix: a faint dithered shimmer.
    Texels,
}

/// The colours a loader is drawn in, as display (sRGB) values 0 to 1: the theme's, so the app's 3D loader can be
/// given the same ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoaderColors {
    /// The empty viewport at its edges, and at its centre.
    pub background: [f32; 3],
    pub background_lift: [f32; 3],
    /// The accent, and a lighter step of it.
    pub accent: [f32; 3],
    pub accent_lift: [f32; 3],
    /// A dot of the plane.
    pub dot: [f32; 3],
    /// A light theme: the mist darkens, not brightens.
    pub light: bool,
}

impl LoaderColors {
    /// The active theme's.
    pub fn of(cx: &App) -> LoaderColors {
        let theme = Theme::get(cx);
        let p = &theme.palette;
        let lift = crate::color::Oklch { l: (p.accent.l + 0.1).min(0.95), ..p.accent };
        LoaderColors { background: p.sunken.srgb(), background_lift: p.card.srgb(), accent: p.accent.srgb(), accent_lift: lift.srgb(), dot: p.muted.srgb(), light: !theme.id.is_dark() }
    }
}

// ── The picture ─────────────────────────────────────────────────────────────────────────────────────────────────
// The same numbers as the app's renderer (`ap_render::preview::loader` and its shader); the app's tests hold the two
// to each other.

/// The dot plane's pitch for a viewport `width` px wide: 16, or 12 in a small pane.
pub fn dot_pitch(width: f32) -> f32 {
    if width < 300.0 { 12.0 } else { 16.0 }
}

/// A dot's radius, px.
pub const DOT_RADIUS: f32 = 0.8;

/// The most nodes and edges the constellation has.
pub const MAX_NODES: usize = 30;
pub const MAX_EDGES: usize = 96;

/// A small integer hash, 0 to 1 (integer steps, so a shader computes the same one).
pub fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(374_761_393).wrapping_add(b.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hsla(c: [f32; 3], a: f32) -> Hsla {
    Rgba { r: c[0].clamp(0.0, 1.0), g: c[1].clamp(0.0, 1.0), b: c[2].clamp(0.0, 1.0), a: a.clamp(0.0, 1.0) }.into()
}

/// The two colours the mist and the constellation are in: the theme's accent leaning to the lighting's.
pub fn tints_of(colors: &LoaderColors, tints: ([f32; 3], [f32; 3])) -> ([f32; 3], [f32; 3]) {
    (mix3(colors.accent, tints.0, 0.4), mix3(colors.accent_lift, tints.1, 0.5))
}

/// The empty viewport under the loader at a point `at` (px) of a viewport `extent` across, at `time` seconds: the
/// vignette and the mist. Also how much mist is there (0 to about 1), which lifts the dots in it.
pub fn backdrop_color(at: (f32, f32), extent: (f32, f32), time: f32, colors: &LoaderColors, tints: ([f32; 3], [f32; 3])) -> ([f32; 3], f32) {
    let (w, h) = (extent.0.max(1.0), extent.1.max(1.0));
    let (nx, ny) = (at.0 / w, at.1 / h);
    // The vignette: the lift in the middle, deepening to past the background in the corners.
    let centre = smooth(0.0, 1.0, 1.0 - ((nx - 0.5) * 1.2).hypot((ny - 0.47) * 1.35));
    let corner = colors.background.map(|c| c * if colors.light { 0.97 } else { 0.78 });
    let base = mix3(corner, colors.background_lift, centre);
    // The mist: a soft band rising to the right, drifting, its density stirred slowly along it.
    let (qx, qy) = ((at.0 - w * 0.5) / h, (at.1 - h * 0.5) / h);
    let t = time;
    let (ox, oy) = (0.05 * (t * 0.11).sin(), 0.04 * (t * 0.083).cos());
    let (dx, dy) = (0.85, -0.527);
    let along = (qx - ox) * dx + (qy - oy) * dy;
    let across = (qx - ox) * -dy + (qy - oy) * dx;
    let band = (-(across / 0.25).powi(2)).exp();
    let stir = 0.68 + 0.32 * (along * 2.6 + t * 0.17).sin() * (across * 4.2 - t * 0.13).cos();
    let (bx, by) = (-0.18 + 0.06 * (t * 0.07).sin(), 0.06 + 0.04 * (t * 0.09).cos());
    let bloom = (-((qx - bx).powi(2) + (qy - by).powi(2)) / 0.07).exp();
    let breath = 0.92 + 0.08 * (t * 0.23).sin();
    let mist = (band * stir * 0.8 + bloom * 0.35) * breath;
    let (a, b) = tints_of(colors, tints);
    let tint = mix3(a, b, smooth(-0.55, 0.65, along + 0.08 * (t * 0.06).sin()));
    let amount = mist * 0.13;
    let mut out = [0.0; 3];
    for i in 0..3 {
        // Light is added on a dark theme (a screen) and taken away on a light one (a multiply towards the tint).
        out[i] = if colors.light { base[i] * (1.0 - amount * 1.6 * (1.0 - tint[i])) } else { 1.0 - (1.0 - base[i]) * (1.0 - (tint[i] * amount)) };
    }
    (out, mist)
}

/// The centre of the plane's dot (`column`, `row`), px: half a pixel into its cell's middle pixel, so at 100% scale a
/// dot is centred on a pixel, not smeared over four.
pub fn dot_centre(column: u32, row: u32, pitch: f32) -> (f32, f32) {
    ((column as f32 + 0.5) * pitch + 0.5, (row as f32 + 0.5) * pitch + 0.5)
}

/// How much a dot of the plane at `n` (0 to 1 across the viewport each way) shows, 0 to 1, with `mist` of mist on it.
pub fn dot_alpha(n: (f32, f32), mist: f32) -> f32 {
    let fade = 1.0 - smooth(0.2, 0.78, ((n.0 - 0.5) * 1.1).hypot(n.1 - 0.5)) * 0.75;
    (0.07 + mist * 0.12) * fade
}

/// How much of the constellation shows at `n`: all of it in the middle, less towards the frame.
pub fn network_fade(n: (f32, f32)) -> f32 {
    1.0 - smooth(0.3, 0.8, (n.0 - 0.5).hypot((n.1 - 0.5) * 1.1)) * 0.6
}

/// A line of the constellation's full width, px, at `scale` device pixels to the px: a hairline, and never thinner
/// than a device pixel.
pub fn hairline(scale: f32) -> f32 {
    0.75f32.max(1.0 / scale.max(0.25))
}

/// One node of the constellation at a moment: where it is (px), its core's radius and how bright it is (0 to 1, its
/// depth and its breath).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub glow: f32,
}

/// A hairline between two nodes, how much it shows (0 to 1), and the position (0 to 1 along `a` → `b`) of a quiet
/// travelling light pulse when one is crossing it (`-1.0` when idle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub alpha: f32,
    pub pulse: f32,
}

/// The constellation of a viewport `extent` across (px) at `time` seconds: a layered field of nodes on a jittered
/// grid overhanging the frame, drifting smoothly by depth, linked by proximity hairlines that form and dissolve as
/// nodes pass each other, with quiet light pulses gliding along strands and gently waking the nodes they reach.
pub fn constellation(extent: (f32, f32), time: f32) -> (Vec<Node>, Vec<Edge>) {
    let (w, h) = (extent.0.max(1.0), extent.1.max(1.0));
    let columns = ((w / 120.0).round() as usize).clamp(2, 6);
    let rows = ((h / 100.0).round() as usize).clamp(2, 5);
    // Overhang the frame slightly so outer strands enter and leave cleanly.
    let (cw, ch) = (w * 1.18 / columns as f32, h * 1.18 / rows as f32);
    let (x0, y0) = (-w * 0.09, -h * 0.09);
    let t = time;
    // Gentle parallax sway: nearer nodes travel further than distant ones.
    let (sx, sy) = ((t * 0.16).sin() * 11.0, (t * 0.12).cos() * 8.0);
    let count = (columns * rows).min(MAX_NODES);
    let mut nodes = Vec::with_capacity(count);
    let mut depth = Vec::with_capacity(count);
    for r in 0..rows {
        for c in 0..columns {
            if nodes.len() == MAX_NODES {
                break;
            }
            let k = (r * columns + c) as u32;
            let (h1, h2, h3, h4) = (hash(k, 1), hash(k, 2), hash(k, 3), hash(k, 4));
            let z = h3;
            let orbit = (0.14 + 0.16 * z) * cw.min(ch);
            let x = x0 + (c as f32 + 0.16 + 0.68 * h1) * cw + orbit * (t * (0.16 + 0.18 * h2) + h4 * TAU).sin() + sx * z;
            let y = y0 + (r as f32 + 0.16 + 0.68 * h2) * ch + orbit * (t * (0.14 + 0.17 * h1) + h3 * TAU).cos() + sy * z;
            let breath = 0.84 + 0.16 * (t * (0.55 + 0.45 * h4) + h1 * TAU).sin();
            nodes.push(Node { x, y, radius: 1.15 + 1.35 * z, glow: (0.42 + 0.50 * z) * breath });
            depth.push(z);
        }
    }
    // Proximity-based links: strands form and dissolve organically as nodes drift.
    let reach = 1.44 * cw.max(ch);
    let mut raw: Vec<(usize, usize, Edge)> = Vec::new();
    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            let (a, b) = (nodes[i], nodes[j]);
            let length = (b.x - a.x).hypot(b.y - a.y);
            if length >= reach {
                continue;
            }
            let alpha = smooth(reach, reach * 0.38, length) * (0.42 + 0.58 * depth[i].min(depth[j]));
            if alpha <= 0.008 {
                continue;
            }
            // Occasional quiet light pulse gliding along strong strands.
            let pair = (i as u32).wrapping_mul(37).wrapping_add(j as u32);
            let seed = hash(pair, 9);
            let period = 3.2 + 4.4 * hash(pair, 10);
            let phase = (t / period + seed).rem_euclid(1.0);
            let pulse = if alpha > 0.24 && phase < 0.24 {
                let p = phase / 0.24;
                if seed < 0.5 { p } else { 1.0 - p }
            } else {
                -1.0
            };
            raw.push((i, j, Edge { a: (a.x, a.y), b: (b.x, b.y), alpha, pulse }));
        }
    }
    if raw.len() > MAX_EDGES {
        raw.sort_by(|x, y| y.2.alpha.total_cmp(&x.2.alpha));
        raw.truncate(MAX_EDGES);
    }
    // A travelling pulse gently wakes the node it departs from or arrives at.
    for &(i, j, e) in &raw {
        if e.pulse >= 0.0 {
            let wake_a = (1.0 - smooth(0.0, 0.24, e.pulse)) * e.alpha * 0.36;
            let wake_b = smooth(0.76, 1.0, e.pulse) * e.alpha * 0.36;
            nodes[i].glow = (nodes[i].glow + wake_a).min(1.0);
            nodes[j].glow = (nodes[j].glow + wake_b).min(1.0);
        }
    }
    let edges = raw.into_iter().map(|(_, _, e)| e).collect();
    (nodes, edges)
}

/// The constellation's colours: its ink (lines and cores) and its glow.
fn network_colors(colors: &LoaderColors, tints: ([f32; 3], [f32; 3])) -> ([f32; 3], [f32; 3]) {
    let (a, b) = tints_of(colors, tints);
    let ink = if colors.light { mix3(colors.accent, colors.dot, 0.35).map(|c| c * 0.9) } else { mix3(colors.dot, b, 0.5) };
    (ink, mix3(a, b, 0.5))
}

/// A smooth wave field, 0 to 1.
fn waves(x: f32, y: f32, t: f32) -> f32 {
    let a = (x * 1.15 + t * 0.9).sin() * (y * 1.05 - t * 0.7).cos();
    let b = ((x * 0.7 - y * 0.8) * 1.9 + t * 1.35).sin() * 0.5;
    let c = ((x * 1.6 + y * 1.3) * 1.4 - t * 1.1).cos() * 0.25;
    (a + b + c) * 0.57 + 0.5
}

/// The 4×4 Bayer thresholds, 0 to 1.
const BAYER: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];

/// Whether texel (`column`, `row`) at (`nx`, `ny`) is lit at `time`, and how strongly the field is on it (0 to 1).
pub fn texel(column: u32, row: u32, (nx, ny): (f32, f32), time: f32) -> (bool, f32) {
    let field = waves(nx * 3.4 + (ny * 2.8 + time * 0.7).sin() * 0.3, ny * 2.6, time * 1.1);
    let level = (field * 0.42 + 0.06).clamp(0.0, 1.0);
    let threshold = (BAYER[(row % 4) as usize][(column % 4) as usize] + 0.5) / 16.0;
    (level > threshold, field)
}

/// A preview's 2D loader: the picture of one moment of it.
///
/// # Use when
/// A preview is loading and there is no viewport to draw the 3D loader in (the first load of a model), or what loads
/// is an image: pass the app's loader clock as `time` and redraw while it runs.
/// # Don't use when
/// Something short is loading in a control or a list: use `ProgressLine`. Over a picture already shown (a reload):
/// leave it alone and let the status pill say it is loading.
/// # Example
/// ```ignore
/// LoaderCanvas::new("preview-loader", seconds).intensity(frame.intensity).tints(warm, cool).animated(true)
/// ```
#[derive(IntoElement)]
pub struct LoaderCanvas {
    id: ElementId,
    motif: LoaderMotif,
    time: f32,
    intensity: f32,
    tints: Option<([f32; 3], [f32; 3])>,
    backdrop: bool,
    animated: bool,
}

impl LoaderCanvas {
    /// `time`: seconds on the app's loader clock; the canvas draws that moment.
    pub fn new(id: impl Into<ElementId>, time: f32) -> Self {
        LoaderCanvas { id: id.into(), motif: LoaderMotif::Constellation, time, intensity: 1.0, tints: None, backdrop: true, animated: false }
    }

    pub fn motif(mut self, motif: LoaderMotif) -> Self {
        self.motif = motif;
        self
    }

    /// How far in the loader is, 0 to 1 (it eases in, and fades out when the load is done).
    pub fn intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity.clamp(0.0, 1.0);
        self
    }

    /// The lighting's two colours (display values), which the mist and the constellation take on; the theme's accent
    /// alone without them.
    pub fn tints(mut self, a: [f32; 3], b: [f32; 3]) -> Self {
        self.tints = Some((a, b));
        self
    }

    /// Paint the empty viewport's colour (the vignette and the mist) under the constellation (on by default). Off,
    /// only the dots and the network are drawn, over whatever is there.
    pub fn backdrop(mut self, backdrop: bool) -> Self {
        self.backdrop = backdrop;
        self
    }

    /// Ask for the next frame after each one drawn, so whoever passes `time` draws again. Windows' "Animation
    /// effects" off overrides it: the picture stands still.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

fn disc(cx: f32, cy: f32, r: f32, color: Hsla, window: &mut Window) {
    window.paint_quad(fill(rect(cx - r, cy - r, r * 2.0, r * 2.0), color).corner_radii(px(r)));
}

/// Paints the constellation motif into `bounds`.
fn paint_constellation(bounds: Bounds<Pixels>, time: f32, intensity: f32, backdrop: bool, colors: &LoaderColors, tints: ([f32; 3], [f32; 3]), window: &mut Window) {
    let (x0, y0, w, h) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height));
    if backdrop {
        // The vignette and the mist in blocks: few enough to paint every frame, and fine enough for gradients this
        // soft to read as smooth.
        let side = ((w * h / 1600.0).sqrt()).max(6.0);
        let (columns, rows) = ((w / side).ceil() as u32, (h / side).ceil() as u32);
        for by in 0..rows {
            for bx in 0..columns {
                let (x, y) = (bx as f32 * side, by as f32 * side);
                let (c, _) = backdrop_color(((x + side * 0.5).min(w), (y + side * 0.5).min(h)), (w, h), time, colors, tints);
                window.paint_quad(fill(rect(x0 + x, y0 + y, side, side), hsla(c, intensity)));
            }
        }
    }
    // The dot plane.
    let pitch = dot_pitch(w);
    let (columns, rows) = ((w / pitch).ceil() as u32, (h / pitch).ceil() as u32);
    for row in 0..rows {
        for column in 0..columns {
            let (mx, my) = dot_centre(column, row, pitch);
            let (_, mist) = backdrop_color((mx, my), (w, h), time, colors, tints);
            let alpha = dot_alpha((mx / w, my / h), mist) * intensity;
            disc(x0 + mx, y0 + my, DOT_RADIUS, hsla(colors.dot, alpha), window);
        }
    }
    // The constellation: hairlines, then each node's soft glow and its core.
    let (nodes, edges) = constellation((w, h), time);
    let (ink, glow) = network_colors(colors, tints);
    let line = hairline(window.scale_factor());
    let pulse_tint = if colors.light { ink } else { glow };
    for e in edges.iter().take(MAX_EDGES) {
        let fade = network_fade(((e.a.0 + e.b.0) * 0.5 / w, (e.a.1 + e.b.1) * 0.5 / h));
        let mut path = PathBuilder::stroke(px(line));
        path.move_to(point(px(x0 + e.a.0), px(y0 + e.a.1)));
        path.line_to(point(px(x0 + e.b.0), px(y0 + e.b.1)));
        if let Ok(path) = path.build() {
            window.paint_path(path, hsla(ink, e.alpha * 0.22 * fade * intensity));
        }
        if e.pulse >= 0.0 {
            let env = (e.pulse * std::f32::consts::PI).sin().max(0.0);
            let px_x = mix(e.a.0, e.b.0, e.pulse);
            let px_y = mix(e.a.1, e.b.1, e.pulse);
            let pfade = network_fade((px_x / w, px_y / h)) * e.alpha * env * intensity;
            if pfade > 0.005 {
                let len = (e.b.0 - e.a.0).hypot(e.b.1 - e.a.1).max(1.0);
                let span = (18.0 / len).min(0.35);
                let (t0, t1) = ((e.pulse - span).max(0.0), (e.pulse + span).min(1.0));
                let mut trail = PathBuilder::stroke(px(line));
                trail.move_to(point(px(x0 + mix(e.a.0, e.b.0, t0)), px(y0 + mix(e.a.1, e.b.1, t0))));
                trail.line_to(point(px(x0 + mix(e.a.0, e.b.0, t1)), px(y0 + mix(e.a.1, e.b.1, t1))));
                if let Ok(trail) = trail.build() {
                    window.paint_path(trail, hsla(pulse_tint, pfade * if colors.light { 0.35 } else { 0.45 }));
                }
                let glow_a = pfade * if colors.light { 0.14 } else { 0.24 };
                disc(x0 + px_x, y0 + px_y, 6.5, hsla(pulse_tint, glow_a * 0.45), window);
                disc(x0 + px_x, y0 + px_y, 2.2, hsla(pulse_tint, glow_a * 0.9), window);
            }
        }
    }
    for n in nodes.iter().take(MAX_NODES) {
        let fade = network_fade((n.x / w, n.y / h)) * intensity;
        let reach = n.radius * 5.0;
        // The glow: rings of a gaussian, widest first.
        let strength = if colors.light { 0.13 } else { 0.32 };
        for k in [1.6, 1.1, 0.7, 0.4] {
            disc(x0 + n.x, y0 + n.y, reach * k, hsla(if colors.light { ink } else { glow }, strength * 0.3 * n.glow * fade), window);
        }
        if n.radius > 2.05 {
            let r = n.radius * 3.1;
            window.paint_quad(quad(rect(x0 + n.x - r, y0 + n.y - r, r * 2.0, r * 2.0), px(r), transparent_black(), px(line), hsla(ink, 0.14 * n.glow * fade), BorderStyle::Solid));
        }
        disc(x0 + n.x, y0 + n.y, n.radius, hsla(ink, 0.78 * n.glow * fade), window);
    }
}

impl RenderOnce for LoaderCanvas {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = LoaderColors::of(cx);
        let animated = self.animated && !cx.reduce_motion();
        let tints = self.tints.unwrap_or((colors.accent, colors.accent_lift));
        let (motif, time, intensity, backdrop) = (self.motif, self.time, self.intensity, self.backdrop);
        let painter = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                if animated {
                    window.request_animation_frame();
                }
                let (x0, y0, w, h) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height));
                if w < 1.0 || h < 1.0 || intensity <= 0.0 {
                    return;
                }
                window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| match motif {
                    LoaderMotif::Constellation => paint_constellation(bounds, time, intensity, backdrop, &colors, tints, window),
                    LoaderMotif::Texels => {
                        const TEXEL: f32 = 8.0;
                        let (columns, rows) = ((w / TEXEL).ceil() as u32, (h / TEXEL).ceil() as u32);
                        let tint = mix3(colors.dot, tints_of(&colors, tints).0, 0.3);
                        for row in 0..rows {
                            for column in 0..columns {
                                let at = ((column as f32 + 0.5) * TEXEL / w, (row as f32 + 0.5) * TEXEL / h);
                                let (lit, field) = texel(column, row, at, time);
                                if lit {
                                    let alpha = (0.05 + field * 0.04) * intensity;
                                    window.paint_quad(fill(rect(x0 + column as f32 * TEXEL, y0 + row as f32 * TEXEL, TEXEL, TEXEL), hsla(tint, alpha)));
                                }
                            }
                        }
                    }
                });
            },
        )
        .size_full();
        div().id(self.id).relative().size_full().overflow_hidden().child(painter)
    }
}

/// Stories: both motifs at a moment, and the constellation half faded.
pub fn stories() -> crate::story::Stories {
    vec![crate::story::Story {
        name: "viewport/loader",
        render: |_, _| {
            let frame = |canvas: LoaderCanvas| div().w(px(280.)).h(px(160.)).child(canvas);
            div()
                .flex()
                .gap(px(12.))
                .child(frame(LoaderCanvas::new("loader-constellation", 1.4).tints([1.0, 0.8, 0.58], [0.6, 0.74, 0.95])))
                .child(frame(LoaderCanvas::new("loader-fading", 1.4).intensity(0.45)))
                .child(frame(LoaderCanvas::new("loader-texels", 1.4).motif(LoaderMotif::Texels).backdrop(false)))
                .into_any_element()
        },
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors() -> LoaderColors {
        LoaderColors { background: [0.07, 0.08, 0.09], background_lift: [0.1, 0.11, 0.14], accent: [0.38, 0.6, 0.97], accent_lift: [0.5, 0.78, 1.0], dot: [0.74, 0.8, 0.88], light: false }
    }

    const TINTS: ([f32; 3], [f32; 3]) = ([1.0, 0.8, 0.58], [0.6, 0.74, 0.95]);

    #[test]
    fn the_dot_plane_is_sixteen_pixels_and_twelve_in_a_small_pane_and_quiet() {
        assert_eq!((dot_pitch(299.9), dot_pitch(300.0), dot_pitch(1600.0)), (12.0, 16.0, 16.0));
        assert_eq!(dot_centre(0, 0, 16.0), (8.5, 8.5));
        assert!(dot_alpha((0.5, 0.5), 1.0) < 0.25 && dot_alpha((0.0, 0.0), 0.0) > 0.0);
        assert!(dot_alpha((0.0, 0.0), 0.0) < dot_alpha((0.5, 0.5), 0.0), "fainter towards the frame");
        assert_eq!(hash(0, 0), 0.0);
        assert_eq!(hairline(1.0), 1.0);
        assert_eq!(hairline(2.0), 0.75);
    }

    #[test]
    fn the_backdrop_is_a_vignette_with_a_mist_that_brightens_a_dark_theme_and_darkens_a_light_one() {
        let dark = colors();
        let lum = |c: [f32; 3]| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        let (corner, _) = backdrop_color((0.0, 0.0), (800.0, 500.0), 2.0, &dark, TINTS);
        assert!(lum(corner) < lum(dark.background), "the corners deepen past the background");
        let (middle, mist) = backdrop_color((400.0, 235.0), (800.0, 500.0), 2.0, &dark, TINTS);
        assert!(mist > 0.3 && lum(middle) > lum(dark.background_lift) && lum(middle) - lum(dark.background_lift) < 0.08, "{middle:?} {mist}");
        let light = LoaderColors { background: [0.9, 0.92, 0.94], background_lift: [0.95, 0.96, 0.97], light: true, ..dark };
        let (middle, _) = backdrop_color((400.0, 235.0), (800.0, 500.0), 2.0, &light, TINTS);
        assert!(lum(middle) < lum(light.background_lift) && lum(middle) > 0.8, "a multiply never brightens, and stays light: {middle:?}");
        assert_ne!(backdrop_color((300.0, 300.0), (800.0, 500.0), 1.0, &dark, TINTS), backdrop_color((300.0, 300.0), (800.0, 500.0), 9.0, &dark, TINTS), "it drifts");
    }

    #[test]
    fn the_constellation_is_sparse_bounded_and_drifts_slowly() {
        for extent in [(180.0, 120.0), (640.0, 480.0), (3840.0, 2160.0)] {
            let (nodes, edges) = constellation(extent, 12.0);
            assert!((4..=MAX_NODES).contains(&nodes.len()) && edges.len() <= MAX_EDGES, "{extent:?}");
            assert!(edges.iter().all(|e| e.alpha > 0.0 && e.alpha <= 1.0));
        }
        let (a, _) = constellation((800.0, 600.0), 3.0);
        let (b, _) = constellation((800.0, 600.0), 3.0 + 1.0 / 60.0);
        assert!(a.iter().zip(&b).all(|(p, q)| (p.x - q.x).hypot(p.y - q.y) < 1.0), "a frame moves no node a pixel");
        let (ink, glow) = network_colors(&colors(), TINTS);
        assert!(ink.iter().chain(&glow).all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn the_texels_are_a_dither_about_a_quarter_of_them_lit() {
        let lit = (0..64u32).flat_map(|c| (0..36u32).map(move |r| (c, r))).filter(|&(c, r)| texel(c, r, (c as f32 / 64.0, r as f32 / 36.0), 2.5).0).count();
        let all = 64 * 36;
        assert!(lit > all / 8 && lit < all * 3 / 4, "{lit} of {all}");
        // It is a dither, not patches: most 4×4 blocks have texels both lit and not.
        let mixed = (0..16u32)
            .flat_map(|bc| (0..9u32).map(move |br| (bc, br)))
            .filter(|&(bc, br)| {
                let block: Vec<bool> = (0..4u32).flat_map(|c| (0..4u32).map(move |r| (bc * 4 + c, br * 4 + r))).map(|(c, r)| texel(c, r, (c as f32 / 64.0, r as f32 / 36.0), 2.5).0).collect();
                block.iter().any(|b| *b) && block.iter().any(|b| !*b)
            })
            .count();
        assert!(mixed > 16 * 9 / 2, "{mixed} of 144 blocks are mixed");
    }
}
