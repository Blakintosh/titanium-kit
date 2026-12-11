//! What Apex's preview pane draws besides the 3D viewport (app-specific): [`CheckerImage`] (a decoded image over an
//! alpha checkerboard), [`ImageTile`] and [`ImageTiles`] (a material's texture slots), [`ChannelPills`] (the image
//! view's channel modes), [`SprayOverlay`] (the recoil preview's reticle, ruler, trail and shot dots, drawn over the
//! render), [`CornerGrip`] (a corner that sizes a pane's width and height in one drag), [`HoldButton`] (a button held
//! down, like a trigger) and [`HoldScope`] (a focus region that hears keys go down and up).
//!
//! Images come in as BGRA bytes ([`bgra_image`]); the app decodes off the UI thread and keeps the result.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

pub use gpui_kit::RenderImage;
use gpui_kit::{
    App, Bounds, ClickEvent, Corners, DispatchPhase, ElementId, Entity, FocusHandle, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, KeyUpEvent, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement as _, PathBuilder, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, canvas, div, fill, point, px, quad, size,
};

use crate::theme::Theme;
use crate::focus::FocusRing as _;
use crate::tokens::{Radius, Text};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type PickHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type ResizeHandler = Rc<dyn Fn(f32, f32, &mut Window, &mut App)>;

/// An image from BGRA bytes (`width × height × 4`, straight alpha). `None` when the sizes don't match.
pub fn bgra_image(width: u32, height: u32, bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

fn image_size(image: &RenderImage) -> (f32, f32) {
    let s = image.size(0);
    (s.width.0 as f32, s.height.0 as f32)
}

/// Where an image `iw × ih` sits in `area`: centred, scaled to fit, and never past its own size when `down_only`.
pub fn fit_image(area: (f32, f32, f32, f32), iw: f32, ih: f32, down_only: bool) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = area;
    if iw <= 0. || ih <= 0. || w <= 0. || h <= 0. {
        return (x, y, 0., 0.);
    }
    let mut scale = (w / iw).min(h / ih);
    if down_only {
        scale = scale.min(1.);
    }
    let (fw, fh) = (iw * scale, ih * scale);
    (x + (w - fw) / 2., y + (h - fh) / 2., fw, fh)
}

/// The checkerboard's squares in `w × h` (8 px), as (x, y) of each alternate square.
fn checker_squares(w: f32, h: f32, side: f32) -> impl Iterator<Item = (f32, f32)> {
    let cols = (w / side).ceil().max(0.) as i32;
    let rows = (h / side).ceil().max(0.) as i32;
    (0..rows).flat_map(move |r| (0..cols).filter(move |c| (r + c) % 2 == 1).map(move |c| (c as f32 * side, r as f32 * side)))
}

fn paint_checker(bounds: Bounds<Pixels>, base: Hsla, alt: Hsla, window: &mut Window) {
    window.paint_quad(fill(bounds, base));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    for (x, y) in checker_squares(w, h, 8.) {
        let b = Bounds::new(bounds.origin + point(px(x), px(y)), size(px(8f32.min(w - x)), px(8f32.min(h - y))));
        window.paint_quad(fill(b, alt));
    }
}

/// A decoded image over an alpha checkerboard of 8 px squares, filling its parent.
///
/// # Use when
/// Showing a texture as it is (an image asset's preview, a material slot's thumbnail).
/// # Don't use when
/// The image is a file the user picked: use `Thumbnail`.
#[derive(IntoElement)]
pub struct CheckerImage {
    id: ElementId,
    image: Option<Arc<RenderImage>>,
    margin: f32,
    down_only: bool,
}

impl CheckerImage {
    pub fn new(id: impl Into<ElementId>, image: Option<Arc<RenderImage>>) -> Self {
        CheckerImage { id: id.into(), image, margin: 0., down_only: false }
    }

    /// Room kept clear around the image.
    pub fn margin(mut self, margin: f32) -> Self {
        self.margin = margin;
        self
    }

    /// Never drawn larger than its own pixels (a small image stays small and sharp).
    pub fn down_only(mut self) -> Self {
        self.down_only = true;
        self
    }
}

impl RenderOnce for CheckerImage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (base, alt) = (p.sunken.hsla(), p.hover.hsla());
        let (image, margin, down_only) = (self.image, self.margin, self.down_only);
        let painter = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                    paint_checker(bounds, base, alt, window);
                    let Some(image) = image else { return };
                    let (iw, ih) = image_size(&image);
                    let area = (
                        f32::from(bounds.origin.x) + margin,
                        f32::from(bounds.origin.y) + margin,
                        f32::from(bounds.size.width) - 2. * margin,
                        f32::from(bounds.size.height) - 2. * margin,
                    );
                    let (x, y, w, h) = fit_image(area, iw, ih, down_only);
                    let at = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
                    window.paint_image(at, at, Corners::default(), image, 0, false).ok();
                });
            },
        )
        .size_full();
        div().id(self.id).role(Role::Image).test_support().relative().size_full().overflow_hidden().child(painter)
    }
}

/// One texture slot: an 84 × 56 px checkerboard thumbnail, the slot's label, the image's name (mono) and a
/// status. Clicking it opens the image. The optional side action inspects it without opening a document.
/// # Use when
/// A source image and its map role appear together in a material preview.
/// # Don't use when
/// Drawing the image itself at full size. Use [`CheckerImage`] for that.
/// # Example
/// ```ignore
/// ImageTile::new("color", "Color map", "wood_c", "1024×512").compact().on_click(open)
/// ```
#[derive(IntoElement)]
pub struct ImageTile {
    id: ElementId,
    image: Option<Arc<RenderImage>>,
    label: SharedString,
    name: SharedString,
    status: SharedString,
    tooltip: Option<SharedString>,
    disabled: bool,
    on_click: Option<ClickHandler>,
    compact: bool,
    action: Option<crate::button::IconButton>,
}

impl ImageTile {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, name: impl Into<SharedString>, status: impl Into<SharedString>) -> Self {
        ImageTile { id: id.into(), image: None, label: label.into(), name: name.into(), status: status.into(), tooltip: None, disabled: false, on_click: None, compact: false, action: None }
    }

    /// Two lines of detail next to a 32 px thumbnail, for a shallow viewport.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// A separate keyboard target beside the tile. It never activates the main action.
    pub fn action(mut self, action: crate::button::IconButton) -> Self {
        self.action = Some(action);
        self
    }

    pub fn image(mut self, image: Option<Arc<RenderImage>>) -> Self {
        self.image = image;
        self
    }

    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }

    /// Greyed; the tooltip still shows.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

fn small_text(s: SharedString, style: Text, color: Hsla) -> impl IntoElement {
    let (size, line, weight, face) = style.metrics();
    div().text_size(size).line_height(line).font_weight(weight).font_family(face.family()).text_color(color).truncate().child(s)
}

/// Show both ends. Many sibling maps differ only in the last two characters.
fn slot_name(name: SharedString) -> SharedString {
    if name.chars().count() <= 11 {
        return name;
    }
    let prefix = name.char_indices().nth(5).map_or(0, |(at, _)| at);
    let suffix = name.char_indices().rev().nth(4).map_or(0, |(at, _)| at);
    format!("{}…{}", &name[..prefix], &name[suffix..]).into()
}

impl RenderOnce for ImageTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let id = self.id.clone();
        let can_open = !self.disabled && self.on_click.is_some();
        let focus = crate::focus::handle(&id, can_open, window, cx);
        let thumb = div()
            .flex_none()
            .w(px(if self.compact { 32. } else { 84. }))
            .h(px(if self.compact { 32. } else { 56. }))
            .rounded(Radius::Xs.px())
            .border_1()
            .border_color(p.border.hsla())
            .overflow_hidden()
            .child(CheckerImage::new(SharedString::from(format!("{id:?}-thumb")), self.image).margin(1.));
        let mut body = div().flex().gap(px(2.));
        if self.compact {
            body = body.items_center().gap(px(6.)).child(thumb).child(
                div().w(px(56.)).flex().flex_col()
                    .child(small_text(self.label, Text::Caption, p.fg.hsla()))
                    .child(small_text(self.status, Text::Micro, p.muted.hsla())),
            );
        } else {
            body = body.w(px(84.)).flex_col().child(thumb)
                .child(small_text(self.label, Text::Caption, p.fg.hsla()))
                .child(small_text(slot_name(self.name.clone()), Text::MonoSmall, p.muted.hsla()))
                .child(small_text(self.status, Text::Micro, p.subtle.hsla()));
        }
        let mut tile = div()
            .id(id)
            .role(Role::Button)
            .aria_label(self.name)
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
            .flex_none()
            .p(px(3.))
            .rounded(Radius::Sm.px())
            .child(body);
        if let Some(tip) = self.tooltip {
            tile = tile.aria_description(tip.clone()).tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
        }
        if self.disabled {
            tile = tile.opacity(0.65);
        } else if let Some(handler) = self.on_click {
            let key = handler.clone();
            let (hover, pressed) = (crate::primitives::whisper(cx), crate::primitives::neutral_wash(cx));
            tile = tile.cursor_pointer().hover(move |s| s.bg(hover)).active(move |s| s.bg(pressed))
                .on_click(move |e, w, cx| handler(e, w, cx))
                .on_key_down(move |event, window, cx| {
                    if crate::focus::is_press(event, &["enter", "space"]) {
                        cx.stop_propagation();
                        key(&ClickEvent::default(), window, cx);
                    }
                });
        }
        div().flex().flex_none().items_center().child(tile).children(self.action)
    }
}

/// Tiles that wrap, 8 px apart; past `max_height` the area scrolls.
#[derive(IntoElement)]
pub struct ImageTiles {
    id: ElementId,
    tiles: Vec<ImageTile>,
    max_height: f32,
}

impl ImageTiles {
    pub fn new(id: impl Into<ElementId>, tiles: Vec<ImageTile>) -> Self {
        ImageTiles { id: id.into(), tiles, max_height: 128. }
    }

    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = h;
        self
    }
}

impl RenderOnce for ImageTiles {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .flex_none()
            .w_full()
            .max_h(px(self.max_height))
            .overflow_y_scroll()
            .child(div().flex().flex_wrap().gap(px(8.)).children(self.tiles))
    }
}

/// A row of pill toggles, one of them on (the image view's RGB / R / G / B / A / N). Clicking the one that's on keeps it on.
#[derive(IntoElement)]
pub struct ChannelPills {
    id: ElementId,
    label: SharedString,
    options: Vec<(SharedString, SharedString)>,
    selected: usize,
    on_pick: Option<PickHandler>,
}

impl ChannelPills {
    /// `options` are (label, tooltip).
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, options: Vec<(SharedString, SharedString)>, selected: usize) -> Self {
        ChannelPills { id: id.into(), label: label.into(), options, selected, on_pick: None }
    }

    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ChannelPills {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let pressed = crate::button::pressed_fill(&p, dark);
        let (size, line, _, face) = Text::Micro.metrics();
        let pills = self.options.into_iter().enumerate().map(|(i, (label, tip))| {
            let on = i == self.selected;
            let handler = self.on_pick.clone();
            let mut pill = div()
                .id(i)
                .role(Role::RadioButton)
                .aria_label(tip.clone())
                .aria_selected(on)
                .aria_toggled(if on { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                .test_support()
                .min_w(px(34.))
                .h(px(22.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(Radius::Xs.px())
                .border_1()
                .text_size(size)
                .line_height(line)
                .font_family(face.family())
                .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
                .child(label);
            // A toggle like `FilterChip`: on is a wash of the accent with the text in it, off a quiet outline that firms
            // up under the pointer and sinks while pressed.
            pill = if on {
                pill.bg(p.accent.with_alpha(0.14).hsla()).border_color(p.accent.with_alpha(0.).hsla()).text_color(p.accent.hsla())
            } else {
                pill.border_color(p.border.hsla())
                    .text_color(p.muted.hsla())
                    .hover(move |s| s.bg(p.hover.hsla()).border_color(p.border_strong.hsla()).text_color(p.fg.hsla()))
                    .active(move |s| s.bg(pressed.hsla()).border_color(p.border_strong.hsla()))
            };
            if let Some(handler) = handler {
                pill = pill.cursor_pointer().on_click(move |_, w, cx| handler(i, w, cx));
            }
            pill
        });
        div().id(self.id).role(Role::RadioGroup).aria_label(self.label).test_support().flex().items_center().gap(px(4.)).children(pills)
    }
}

// ── The recoil preview's spray overlay ───────────────────────────────────────────────────────────────────────────────

/// How far the ruler reaches, degrees.
pub const RULER_DEGREES: i32 = 10;

/// Screen pixels from the centre per unit of tan(angle): the first-person camera's focal length for a render `height`
/// tall at `cg_fov` (horizontal degrees at 4:3, Hor+).
pub fn focal_length(height: f64, cg_fov: f64) -> f64 {
    let half = cg_fov.clamp(1.0, 170.0) * std::f64::consts::PI / 360.0;
    height * 0.5 / (0.75 * half.tan())
}

/// Where a view direction of (pitch, yaw) degrees lands from the centre: up for negative pitch, left for positive yaw.
pub fn spray_offset(pitch: f32, yaw: f32, focal: f64) -> (f64, f64) {
    let d2r = std::f64::consts::PI / 180.0;
    (-focal * (f64::from(yaw) * d2r).tan(), focal * (f64::from(pitch) * d2r).tan())
}

/// The ruler's ticks: (radius px, half length px), every degree (only 5° and 10° when under 6 px a degree), longer at 5°
/// and 10°, stopping past the render's longer side.
pub fn ruler_ticks(focal: f64, width: f64, height: f64) -> Vec<(f64, f64)> {
    let per_degree = focal * (std::f64::consts::PI / 180.0).tan();
    let step = if per_degree >= 6.0 { 1 } else { 5 };
    let mut out = Vec::new();
    let mut d = step;
    while d <= RULER_DEGREES {
        let r = focal * (f64::from(d) * std::f64::consts::PI / 180.0).tan();
        if r > width.max(height) {
            break;
        }
        out.push((r, if d % 5 == 0 { 4.0 } else { 2.0 }));
        d += step;
    }
    out
}

/// The trail's points as drawn: a point under a pixel from the last drawn one is skipped (the last is always drawn).
pub fn trail_points(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for (i, &p) in points.iter().enumerate() {
        if let Some(&prev) = out.last()
            && i < points.len() - 1
            && (p.0 - prev.0).abs() < 1.0
            && (p.1 - prev.1).abs() < 1.0
        {
            continue;
        }
        out.push(p);
    }
    out
}

/// The recoil preview's spray, drawn over the render as UI so the frame underneath is untouched: a reticle (a cross
/// with an open centre, gap 4, arms 9), a degree ruler out to 10° on both axes, the view's path through the last burst
/// and one dot per round (radius 2.5; the latest 3.0 in the accent), outlined so they read on a bright sky. Angles map to
/// the screen as the first-person camera projects them, so the pattern scales with the pane. Hairlines are one device
/// pixel, snapped. It takes no input.
#[derive(IntoElement)]
pub struct SprayOverlay {
    id: ElementId,
    cg_fov: f64,
    trail: Vec<(f32, f32)>,
    dots: Vec<(f32, f32)>,
    show_spray: bool,
}

impl SprayOverlay {
    pub fn new(id: impl Into<ElementId>, cg_fov: f64) -> Self {
        SprayOverlay { id: id.into(), cg_fov, trail: Vec::new(), dots: Vec::new(), show_spray: true }
    }

    /// The path, as (pitch, yaw) degrees.
    pub fn trail(mut self, points: Vec<(f32, f32)>) -> Self {
        self.trail = points;
        self
    }

    /// One (pitch, yaw) per round, oldest first.
    pub fn dots(mut self, points: Vec<(f32, f32)>) -> Self {
        self.dots = points;
        self
    }

    /// Off: only the reticle and ruler (the module doesn't compute view angles).
    pub fn show_spray(mut self, on: bool) -> Self {
        self.show_spray = on;
        self
    }
}

impl RenderOnce for SprayOverlay {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (mark, latest, trace, outline) = (p.fg.hsla(), p.accent.hsla(), p.fg.with_alpha(0.55).hsla(), p.base.with_alpha(0.8).hsla());
        let (fov, trail, dots, show) = (self.cg_fov, self.trail, self.dots, self.show_spray);
        let painter = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let (w, h) = (f64::from(f32::from(bounds.size.width)), f64::from(f32::from(bounds.size.height)));
                if w < 1.0 || h < 1.0 {
                    return;
                }
                let scale = f64::from(window.scale_factor());
                let device = scale.round().max(1.0);
                let hair = device / scale;
                let snap = |v: f64| ((v * scale).floor() + 0.5 * device) / scale;
                let (ox, oy) = (f64::from(f32::from(bounds.origin.x)), f64::from(f32::from(bounds.origin.y)));
                let (cx0, cy0) = (snap(w / 2.0), snap(h / 2.0));
                let focal = focal_length(h, fov);
                let line = |x0: f64, y0: f64, x1: f64, y1: f64, color: Hsla, window: &mut Window| {
                    // Axis-aligned hairlines as quads, centred on the snapped coordinate.
                    let (x, y, lw, lh) = if (y0 - y1).abs() < f64::EPSILON {
                        (x0.min(x1), y0 - hair / 2.0, (x1 - x0).abs(), hair)
                    } else {
                        (x0 - hair / 2.0, y0.min(y1), hair, (y1 - y0).abs())
                    };
                    let b = Bounds::new(point(px((ox + x) as f32), px((oy + y) as f32)), size(px(lw as f32), px(lh as f32)));
                    window.paint_quad(fill(b, color));
                };
                window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                    for (r, len) in ruler_ticks(focal, w, h) {
                        let (up, down, left, right) = (snap(cy0 - r), snap(cy0 + r), snap(cx0 - r), snap(cx0 + r));
                        line(cx0 - len, up, cx0 + len, up, trace, window);
                        line(cx0 - len, down, cx0 + len, down, trace, window);
                        line(left, cy0 - len, left, cy0 + len, trace, window);
                        line(right, cy0 - len, right, cy0 + len, trace, window);
                    }
                    let (gap, arm) = (4.0, 9.0);
                    line(cx0 - gap - arm, cy0, cx0 - gap, cy0, mark, window);
                    line(cx0 + gap, cy0, cx0 + gap + arm, cy0, mark, window);
                    line(cx0, cy0 - gap - arm, cx0, cy0 - gap, mark, window);
                    line(cx0, cy0 + gap, cx0, cy0 + gap + arm, mark, window);
                    if !show {
                        return;
                    }
                    let centre = (w / 2.0, h / 2.0);
                    let at = |(pitch, yaw): (f32, f32)| {
                        let (dx, dy) = spray_offset(pitch, yaw, focal);
                        (centre.0 + dx, centre.1 + dy)
                    };
                    if trail.len() > 1 {
                        let pts = trail_points(&trail.iter().map(|&q| at(q)).collect::<Vec<_>>());
                        let mut path = PathBuilder::stroke(px(hair as f32));
                        for (i, (x, y)) in pts.iter().enumerate() {
                            let pt = point(px((ox + x) as f32), px((oy + y) as f32));
                            if i == 0 {
                                path.move_to(pt);
                            } else {
                                path.line_to(pt);
                            }
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, trace);
                        }
                    }
                    let n = dots.len();
                    for (i, &d) in dots.iter().enumerate() {
                        let is_latest = i + 1 == n;
                        let r = if is_latest { 3.0 } else { 2.5 };
                        let (x, y) = at(d);
                        let b = Bounds::new(point(px((ox + x - r) as f32), px((oy + y - r) as f32)), size(px((2.0 * r) as f32), px((2.0 * r) as f32)));
                        window.paint_quad(quad(b, px(r as f32), if is_latest { latest } else { mark }, px(hair as f32), outline, gpui_kit::BorderStyle::default()));
                    }
                });
            },
        )
        .size_full();
        div().id(self.id).absolute().top_0().left_0().size_full().child(painter)
    }
}

// ── A corner that sizes two ways ─────────────────────────────────────────────────────────────────────────────────────

/// Content with a grip at its bottom-left corner: dragging it moves the left edge and the bottom edge together (a
/// right-hand column's width and its top pane's height); a double-click resets.
#[derive(IntoElement)]
pub struct CornerGrip {
    id: ElementId,
    content: gpui_kit::AnyElement,
    width: f32,
    height: f32,
    on_resize: Option<ResizeHandler>,
    on_release: Option<Handler>,
    on_reset: Option<Handler>,
    tip: Option<SharedString>,
}

impl CornerGrip {
    /// `width` and `height` are the sizes now; a drag reports `width − dx` and `height + dy` from the press.
    pub fn new(id: impl Into<ElementId>, width: f32, height: f32, content: impl IntoElement) -> Self {
        CornerGrip { id: id.into(), content: content.into_any_element(), width, height, on_resize: None, on_release: None, on_reset: None, tip: None }
    }

    pub fn on_resize(mut self, handler: impl Fn(f32, f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_resize = Some(Rc::new(handler));
        self
    }

    pub fn on_release(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_release = Some(Rc::new(handler));
        self
    }

    pub fn on_reset(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(handler));
        self
    }

    /// What the grip says when the pointer rests on it.
    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }
}

/// Where a grip drag started: the pointer, and the sizes then.
type GripStart = Option<(f32, f32, f32, f32)>;

impl RenderOnce for CornerGrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let key = SharedString::from(format!("{:?}-grip", self.id));
        let start: Entity<Cell<GripStart>> = window.use_keyed_state(ElementId::from(key.clone()), cx, |_, _| Cell::new(None));
        let (w0, h0) = (self.width, self.height);
        let (down, moving, up) = (start.clone(), start.clone(), start);
        let (resize, release, reset) = (self.on_resize, self.on_release, self.on_reset);
        let line = p.border_strong.hsla();
        let accent = p.accent.hsla();
        let glyph = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                // Two short hairlines meeting at the corner.
                let o = bounds.origin;
                window.paint_quad(fill(Bounds::new(o + point(px(3.), px(3.)), size(px(1.), px(8.))), line));
                window.paint_quad(fill(Bounds::new(o + point(px(3.), px(10.)), size(px(8.), px(1.))), line));
            },
        )
        .size_full();
        let tip = self.tip.clone();
        let grip = div()
            .id(ElementId::from(key.clone()))
            .role(Role::Splitter)
            .aria_label("Resize the preview")
            .test_support()
            .absolute()
            .left_0()
            .bottom_0()
            .size(px(14.))
            .occlude()
            .cursor_nesw_resize()
            .hover(move |s| s.bg(accent.opacity(0.2)))
            .child(glyph)
            .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                cx.stop_propagation();
                if e.click_count == 2 {
                    down.read(cx).set(None);
                    if let Some(reset) = &reset {
                        reset(window, cx);
                    }
                    return;
                }
                down.read(cx).set(Some((f32::from(e.position.x), f32::from(e.position.y), w0, h0)));
            });
        let grip = match tip {
            Some(tip) => grip.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx)),
            None => grip,
        };
        let resize_move = resize.clone();
        let tracker = canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let (moving, up) = (moving.clone(), up.clone());
                let resize = resize_move.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let Some((x, y, w, h)) = moving.read(cx).get() else { return };
                    if e.pressed_button != Some(MouseButton::Left) {
                        moving.read(cx).set(None);
                        return;
                    }
                    if let Some(r) = &resize {
                        r(w - (f32::from(e.position.x) - x), h + (f32::from(e.position.y) - y), window, cx);
                    }
                });
                let release = release.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || e.button != MouseButton::Left || up.read(cx).get().is_none() {
                        return;
                    }
                    up.read(cx).set(None);
                    if let Some(r) = &release {
                        r(window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0();
        div().id(self.id).relative().flex().flex_col().flex_none().child(self.content).child(tracker).child(grip)
    }
}

// ── A button held like a trigger ─────────────────────────────────────────────────────────────────────────────────────

/// A button that is held: pressing it (the mouse, or Space while it has focus) calls `on_press`, letting go calls
/// `on_release`; Enter is one `on_click` (a press and release in one).
#[derive(IntoElement)]
pub struct HoldButton {
    id: ElementId,
    label: SharedString,
    tooltip: Option<SharedString>,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_press: Option<Handler>,
    on_release: Option<Handler>,
    on_click: Option<Handler>,
}

impl HoldButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        HoldButton { id: id.into(), label: label.into(), tooltip: None, disabled: false, focus: None, on_press: None, on_release: None, on_click: None }
    }

    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }

    /// Greyed; the tooltip still shows.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The button's focus (a tab stop).
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    pub fn on_release(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_release = Some(Rc::new(handler));
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for HoldButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let wear = crate::elevation::control(cx);
        let (size, line, weight, face) = Text::Caption.metrics();
        let held: Entity<Cell<bool>> = window.use_keyed_state(ElementId::from(SharedString::from(format!("{:?}-held", self.id))), cx, |_, _| Cell::new(false));
        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label.clone())
            .test_support()
            .min_w(px(64.))
            .h(px(24.))
            .px(px(10.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(p.border.hsla())
            .bg(p.raised.hsla())
            .text_size(size)
            .line_height(line)
            .font_weight(weight)
            .font_family(face.family())
            .text_color(p.fg.hsla())
            .child(self.label);
        if let Some(focus) = &self.focus {
            el = el.track_focus(focus);
        }
        if let Some(tip) = self.tooltip {
            el = el.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
        }
        if self.disabled {
            return el.text_color(p.subtle.hsla());
        }
        let el = el.shadow(wear);
        let (press, release, click) = (self.on_press, self.on_release, self.on_click);
        let (p1, r1, r2, p2, r3, c1, c2) = (press.clone(), release.clone(), release.clone(), press, release, click.clone(), click);
        let (h1, h2, h3, h4, h5) = (held.clone(), held.clone(), held.clone(), held.clone(), held);
        el.cursor_pointer()
            // Assistive technology gets one press and release: the click (Enter's).
            .on_a11y_action(gpui_kit::AccessibleAction::Click, move |_, window, cx| {
                if let Some(f) = &c2 {
                    f(window, cx);
                }
            })
            .hover(move |s| s.bg(p.hover.hsla()).border_color(p.border_strong.hsla()))
            // Held, it sinks (no edge) into the accent's wash: what it does runs for as long as it is held.
            .active(move |s| s.bg(p.accent.with_alpha(0.22).hsla()).border_color(p.accent.hsla()).shadow(Vec::new()))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                h1.read(cx).set(true);
                if let Some(f) = &p1 {
                    f(window, cx);
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                if h2.read(cx).replace(false)
                    && let Some(f) = &r1
                {
                    f(window, cx);
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                if h3.read(cx).replace(false)
                    && let Some(f) = &r2
                {
                    f(window, cx);
                }
            })
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "space" if !e.is_held => {
                        cx.stop_propagation();
                        h4.read(cx).set(true);
                        if let Some(f) = &p2 {
                            f(window, cx);
                        }
                    }
                    "space" => cx.stop_propagation(),
                    "enter" => {
                        cx.stop_propagation();
                        if let Some(f) = &c1 {
                            f(window, cx);
                        }
                    }
                    _ => {}
                }
            })
            .on_key_up(move |e: &KeyUpEvent, window, cx| {
                if e.keystroke.key == "space" && h5.read(cx).replace(false) {
                    cx.stop_propagation();
                    if let Some(f) = &r3 {
                        f(window, cx);
                    }
                }
            })
    }
}

/// A focusable region that hears keys go down and up, and presses inside it (the recoil preview's trigger: Space held).
/// It lays out like a filled vertical stack, as `KeyScope`.
#[derive(IntoElement)]
pub struct HoldScope {
    inner: gpui_kit::Stateful<gpui_kit::Div>,
}

impl HoldScope {
    pub fn new(id: impl Into<ElementId>, context: &'static str, focus: &FocusHandle) -> Self {
        HoldScope { inner: div().id(id.into()).key_context(context).track_focus(focus).size_full().flex().flex_col() }
    }

    pub fn on_action<A: gpui_kit::Action>(mut self, handler: impl Fn(&A, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_action(handler);
        self
    }

    /// Keys no focused element inside took.
    pub fn on_key_down(mut self, handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_key_down(handler);
        self
    }

    pub fn on_key_up(mut self, handler: impl Fn(&KeyUpEvent, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_key_up(handler);
        self
    }

    /// A left press anywhere inside (after whatever was pressed handled it).
    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_mouse_down(MouseButton::Left, move |_, window, cx| handler(window, cx));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.inner = self.inner.child(child);
        self
    }
}

impl RenderOnce for HoldScope {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.inner
    }
}

// ── Layout helpers ───────────────────────────────────────────────────────────────────────────────────────────────

/// `cached_view` at a width the user sized (a right-hand column under a corner grip), in px.
pub fn cached_view_px<V: gpui_kit::Render>(view: &gpui_kit::Entity<V>, width: f32) -> gpui_kit::AnyElement {
    view.clone().cached(gpui_kit::StyleRefinement::default().w(px(width)).min_h_0().flex_none().flex().flex_col()).into_any_element()
}

/// Two panes stacked (with an optional handle between): the bottom asks for `bottom_height`, but the top always keeps
/// `top_min` (the bottom gives way, down to `bottom_min`). An xanim editor's preview over its notetracks dock.
#[derive(IntoElement)]
pub struct KeepRoom {
    top: gpui_kit::AnyElement,
    middle: Option<gpui_kit::AnyElement>,
    bottom: gpui_kit::AnyElement,
    bottom_height: f32,
    top_min: f32,
    bottom_min: f32,
}

impl KeepRoom {
    pub fn new(top: impl IntoElement, bottom: impl IntoElement, bottom_height: f32) -> Self {
        KeepRoom { top: top.into_any_element(), middle: None, bottom: bottom.into_any_element(), bottom_height, top_min: 0., bottom_min: 0. }
    }

    /// Between the two (a splitter): it takes no height of its own but straddles the seam, so the panes meet edge to
    /// edge (the sharp look's hairline) and its grab strip reaches into both.
    pub fn middle(mut self, middle: impl IntoElement) -> Self {
        self.middle = Some(middle.into_any_element());
        self
    }

    pub fn top_min(mut self, h: f32) -> Self {
        self.top_min = h;
        self
    }

    pub fn bottom_min(mut self, h: f32) -> Self {
        self.bottom_min = h;
        self
    }
}

/// How far above the seam [`KeepRoom::middle`] starts: half a row splitter's strip.
const MIDDLE_REACH: f32 = 5.;

impl RenderOnce for KeepRoom {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(div().flex().flex_col().flex_1().min_h(px(self.top_min)).child(self.top))
            .children(self.middle.map(|m| {
                div().flex_none().h(px(0.)).relative().child(div().absolute().left_0().right_0().top(px(-MIDDLE_REACH)).child(m))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_grow(0.)
                    .flex_shrink(1.)
                    .flex_basis(px(self.bottom_height))
                    .h(px(self.bottom_height))
                    .min_h(px(self.bottom_min))
                    .child(self.bottom),
            )
    }
}

/// The empty room in a row (as `spacer`), which hears a double-click: a toolbar's blank stretch that folds its pane.
#[derive(IntoElement)]
pub struct ActiveSpacer {
    id: ElementId,
    on_double_click: Option<Handler>,
}

impl ActiveSpacer {
    pub fn new(id: impl Into<ElementId>) -> Self {
        ActiveSpacer { id: id.into(), on_double_click: None }
    }

    pub fn on_double_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_double_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ActiveSpacer {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut d = div().id(self.id).flex_1().self_stretch().min_h(px(1.));
        if let Some(handler) = self.on_double_click {
            d = d.on_mouse_down(MouseButton::Left, move |e, window, cx| {
                if e.click_count == 2 {
                    handler(window, cx);
                }
            });
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_names_preserve_the_distinguishing_suffix_even_for_unicode() {
        assert_eq!(super::slot_name("oak_c".into()).as_ref(), "oak_c");
        assert_eq!(super::slot_name("i_fan_palm_tree_bark_01_n".into()).as_ref(), "i_fan…_01_n");
        assert_eq!(super::slot_name("árbol_largo_01_g".into()).as_ref(), "árbol…_01_g");
    }

    #[test]
    fn images_fit_centred_and_down_only_keeps_their_size() {
        assert_eq!(fit_image((0., 0., 100., 100.), 50., 25., true), (25., 37.5, 50., 25.));
        assert_eq!(fit_image((0., 0., 100., 100.), 50., 25., false), (0., 25., 100., 50.));
        assert_eq!(fit_image((10., 10., 100., 50.), 400., 400., true), (35., 10., 50., 50.));
    }

    #[test]
    fn the_checkerboard_alternates_squares() {
        let squares: Vec<_> = checker_squares(16., 16., 8.).collect();
        assert_eq!(squares, vec![(8., 0.), (0., 8.)]);
    }

    #[test]
    fn spray_projects_as_the_first_person_camera() {
        // At cg_fov 65 a 400 px tall render: focal = 200 / (0.75·tan 32.5°).
        let f = focal_length(400.0, 65.0);
        assert!((f - 200.0 / (0.75 * (32.5f64.to_radians()).tan())).abs() < 1e-9);
        let (x, y) = spray_offset(-2.0, 1.0, f);
        assert!(x < 0.0 && y < 0.0, "up and left");
        assert!((y + f * 2f64.to_radians().tan()).abs() < 1e-9);
    }

    #[test]
    fn the_ruler_ticks_every_degree_or_every_five() {
        let wide = ruler_ticks(1000.0, 4000.0, 4000.0);
        assert_eq!(wide.len(), 10);
        assert_eq!(wide[4].1, 4.0);
        assert_eq!(wide[0].1, 2.0);
        let crowded = ruler_ticks(200.0, 4000.0, 4000.0);
        assert_eq!(crowded.len(), 2);
        // Stops past the longer side.
        assert!(ruler_ticks(1000.0, 50.0, 50.0).len() < 3);
    }

    #[test]
    fn the_trail_skips_points_under_a_pixel_but_keeps_the_last() {
        let pts = [(0.0, 0.0), (0.4, 0.2), (0.6, 0.6), (5.0, 5.0), (5.2, 5.1)];
        assert_eq!(trail_points(&pts), vec![(0.0, 0.0), (5.0, 5.0), (5.2, 5.1)]);
    }

    #[test]
    fn bgra_images_need_matching_sizes() {
        assert!(bgra_image(2, 2, vec![0; 16]).is_some());
        assert!(bgra_image(2, 2, vec![0; 15]).is_none());
    }
}
