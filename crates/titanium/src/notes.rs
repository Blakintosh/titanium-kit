//! What Apex's notetracks dock draws (app-specific): [`NoteLanes`], the timeline of notes as pills in lanes under a
//! frame ruler; [`RowSplitter`], the handle between the preview and the dock; and [`NoteRowFrame`], one row of the
//! dock's table.
//!
//! The lanes are draw-only: the app lays the pills out (a pure function of the notes and the width, so it is tested
//! without a window) and hands this a [`LanesScene`]; pointer and keys come back as [`LanesPointer`] and
//! [`LaneKey`] in the lanes' own coordinates. Playback redraws cost one pass over the pills.

use std::cell::Cell;
use std::rc::Rc;

use crate::menu_view::ContextMenuExt as _;
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Bounds, Context, DispatchPhase, DragMoveEvent, ElementId, Entity, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, RenderOnce, Role,
    ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, TextAlign, TextRun, Window, anchored, canvas,
    deferred, div, fill, point, px, quad, size,
};

use crate::menu::{MenuEntry, MenuKeys as _, MenuPoint};
use crate::color::Oklch;
use crate::theme::{Kind, Palette, Theme};
use crate::elevation::{Elevate as _, Elevation};
use crate::tokens::Text;

/// The text style of the lanes' labels, pills and ruler.
pub const LANE_TEXT: Text = Text::Caption;

/// How wide `text` draws in the lanes' text style (for the app's layout).
pub fn lane_text_width(text: &str, window: &Window) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let (size, _, weight, face) = LANE_TEXT.metrics();
    let mut font = gpui_kit::font(face.family());
    font.weight = weight;
    let run = TextRun { len: text.len(), font, color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().layout_line(text, size, &[run], None).width)
}

/// One lane's band: its name in the label column and its well across the track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaneBand {
    pub name: SharedString,
    pub top: f32,
    pub height: f32,
    /// The lane the keys act on, shown while the lanes have keyboard focus.
    pub current: bool,
    /// A read-only lane (the xanim's own notes): its name drawn fainter.
    pub faint: bool,
}

/// One note's pill.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LanePill {
    pub key: SharedString,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// `None` when the pill is too narrow for text.
    pub text: Option<SharedString>,
    /// Exported in the xanim: outlined only, filled when hovered or selected.
    pub read_only: bool,
    pub selected: bool,
    pub hover: bool,
    pub problem: bool,
    /// A sound that can't play here: its edge is faint.
    pub silent: bool,
    /// Past the clip's last frame: its edge is on the right.
    pub past_end: bool,
    /// The marker being dragged, left where it was.
    pub faded: bool,
    /// Its kind, as a stripe on the pill's left edge (a note's action; the xanim's own notes are muted).
    pub kind: Option<Kind>,
}

/// Everything the lanes draw, in their own coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LanesScene {
    /// The width this scene was laid out for; the lanes report their real width when it differs.
    pub width: f32,
    pub height: f32,
    pub track_left: f32,
    /// The track's whole width, which can be wider than the lanes (then it scrolls sideways).
    pub track_width: f32,
    /// How far the track is scrolled sideways; everything but the lane names is placed on the whole track.
    pub scroll_x: f32,
    /// How wide the wells draw (0: `track_width`): the lanes' own width less the label column when the track scrolls.
    pub well_width: f32,
    pub ruler_top: f32,
    pub ruler_height: f32,
    pub bottom: f32,
    /// Ruler labels: their left edge and text.
    pub ruler: Vec<(f32, SharedString)>,
    /// What the ruler says instead of frames ("The anim isn't loaded…").
    pub ruler_note: Option<SharedString>,
    pub lanes: Vec<LaneBand>,
    pub pills: Vec<LanePill>,
    pub playhead: Option<f32>,
    /// Where the playhead was parked when a drag began (dashed).
    pub parked: Option<f32>,
    /// The frame a drag would drop on (its x and label), over the ruler.
    pub drop: Option<(f32, SharedString)>,
    pub focus_ring: bool,
    /// The hover tip: the left edge and top of the pill it names, and its lines.
    pub tip: Option<(f32, f32, SharedString)>,
}

/// The frame grid behind the lanes' notes ([`NoteLanes::grid`]): a faint hairline on every frame where frames are wide
/// enough to tell apart, and a firmer one every `major_every` frames, in the same track coordinates as the pills.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneGrid {
    /// The x of frame 0 on the whole track (as a pill's `x`).
    pub origin_px: f32,
    /// How wide one frame is.
    pub frame_px: f32,
    /// The clip's last frame: the grid stops there.
    pub frames: u32,
    /// Every how many frames a line is drawn firmer (5 by default; 0 draws none firmer).
    pub major_every: u32,
}

impl Default for LaneGrid {
    fn default() -> Self {
        LaneGrid { origin_px: 0., frame_px: 0., frames: 0, major_every: 5 }
    }
}

impl LaneGrid {
    /// Frames narrower than this get no line of their own: the lines would merge into a tint.
    pub const MIN_FRAME_PX: f32 = 6.;

    /// A grid from frame 0 at `origin_px` to frame `frames`, `frame_px` apart, firmer every fifth frame.
    pub fn new(origin_px: f32, frame_px: f32, frames: u32) -> Self {
        LaneGrid { origin_px, frame_px, frames, ..LaneGrid::default() }
    }

    /// Every how many frames a line is drawn firmer.
    pub fn major_every(mut self, frames: u32) -> Self {
        self.major_every = frames;
        self
    }

    /// The frames to draw between `left` and `right` on the track (clamped to the clip) and the step between them:
    /// every frame, or only the firmer ones when single frames are too narrow. `None` when even those would crowd.
    fn visible(&self, left: f32, right: f32) -> Option<(u32, u32, u32)> {
        if self.frame_px <= 0. || right < left {
            return None;
        }
        let step = if self.frame_px >= Self::MIN_FRAME_PX {
            1
        } else if self.major_every > 0 && self.frame_px * self.major_every as f32 >= Self::MIN_FRAME_PX {
            self.major_every
        } else {
            return None;
        };
        let first = ((left - self.origin_px) / self.frame_px).ceil().max(0.);
        let last = ((right - self.origin_px) / self.frame_px).floor().min(self.frames as f32);
        if first > last {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "both within 0..=frames here")]
        let (first, last) = (first as u32, last as u32);
        let first = first.div_ceil(step) * step;
        (first <= last).then_some((first, last, step))
    }
}

/// Pointer input on the lanes, in their own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LanesPointer {
    Down { x: f32, y: f32, clicks: usize, shift: bool, alt: bool },
    /// Any move in the window while the lanes are drawn: `inside` says whether it is over them, `pressed` whether the
    /// left button is held.
    Move { x: f32, y: f32, shift: bool, alt: bool, inside: bool, pressed: bool },
    Up { x: f32, y: f32 },
    /// A right press (the note menu opens from it).
    Context { x: f32, y: f32 },
}

/// A key pressed while the lanes have the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneKey {
    pub key: SharedString,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// A wheel turn over the lanes, in their own coordinates: `x` is the pointer's, `dx`/`dy` how far it turned in
/// pixels (down and right positive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LanesWheel {
    pub x: f32,
    pub dx: f32,
    pub dy: f32,
    pub ctrl: bool,
    pub shift: bool,
}

/// How many pixels a notch of a line-based wheel turns.
const WHEEL_NOTCH: f32 = 40.;

type WheelHandler = Rc<dyn Fn(LanesWheel, &mut Window, &mut App) -> bool>;
type PointerHandler = Rc<dyn Fn(LanesPointer, &mut Window, &mut App)>;
type KeyHandler = Rc<dyn Fn(&LaneKey, &mut Window, &mut App) -> bool>;
type WidthHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type MenuSource = Rc<dyn Fn(f32, f32, &mut Window, &mut App) -> Vec<MenuEntry>>;

/// The notetracks dock's timeline: a frame ruler over one well per lane, each note a pill on its frame, the playhead
/// across them all.
///
/// # Use when
/// Apex's notetracks dock (app-specific).
/// # Don't use when
/// Anything else: a plain range with marks is `SliderMarks`.
/// # Example
/// ```ignore
/// NoteLanes::new("note-lanes", "Notetracks timeline", help, scene, &focus).on_pointer(…).on_key(…).on_width(…)
/// ```
#[derive(IntoElement)]
pub struct NoteLanes {
    id: ElementId,
    label: SharedString,
    help: SharedString,
    scene: LanesScene,
    focus: FocusHandle,
    on_pointer: Option<PointerHandler>,
    on_key: Option<KeyHandler>,
    on_width: Option<WidthHandler>,
    on_wheel: Option<WheelHandler>,
    menu: Option<MenuSource>,
    grid: Option<LaneGrid>,
}

impl NoteLanes {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, help: impl Into<SharedString>, scene: LanesScene, focus: &FocusHandle) -> Self {
        NoteLanes {
            id: id.into(),
            label: label.into(),
            help: help.into(),
            scene,
            focus: focus.clone(),
            on_pointer: None,
            on_key: None,
            on_width: None,
            on_wheel: None,
            menu: None,
            grid: None,
        }
    }

    /// A frame grid in the wells, behind the notes: a hairline on every frame wide enough, firmer every fifth.
    pub fn grid(mut self, grid: LaneGrid) -> Self {
        self.grid = Some(grid);
        self
    }

    pub fn on_pointer(mut self, handler: impl Fn(LanesPointer, &mut Window, &mut App) + 'static) -> Self {
        self.on_pointer = Some(Rc::new(handler));
        self
    }

    /// Keys while focused; return true for a key used (it goes no further).
    pub fn on_key(mut self, handler: impl Fn(&LaneKey, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_key = Some(Rc::new(handler));
        self
    }

    /// The lanes were laid out at a width other than the scene's: lay them out again for it.
    pub fn on_width(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_width = Some(Rc::new(handler));
        self
    }

    /// The wheel over the lanes (scrolling and zooming the track); return true when it was used, so it goes no further.
    pub fn on_wheel(mut self, handler: impl Fn(LanesWheel, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_wheel = Some(Rc::new(handler));
        self
    }

    /// The right-click menu, for the point pressed.
    pub fn menu(mut self, source: impl Fn(f32, f32, &mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Self {
        self.menu = Some(Rc::new(source));
        self
    }
}

fn hsla(c: Oklch, alpha: f32) -> Hsla {
    c.with_alpha(alpha).hsla()
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w.max(0.)), px(h.max(0.))))
}

struct Painter<'a> {
    origin: gpui_kit::Point<Pixels>,
    p: &'a Palette,
}

impl<'a> Painter<'a> {
    /// The same painter with the origin moved left by the track's scroll.
    fn scrolled(&self, dx: f32) -> Painter<'a> {
        Painter { origin: self.origin - point(px(dx), px(0.)), p: self.p }
    }

    fn at(&self, b: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::new(self.origin + b.origin, b.size)
    }

    fn fill(&self, b: Bounds<Pixels>, color: Hsla, radius: f32, window: &mut Window) {
        window.paint_quad(fill(self.at(b), color).corner_radii(px(radius)));
    }

    fn frame(&self, b: Bounds<Pixels>, background: Hsla, edge: Hsla, width: f32, radius: f32, window: &mut Window) {
        window.paint_quad(quad(self.at(b), px(radius), background, px(width), edge, gpui_kit::BorderStyle::default()));
    }

    #[allow(clippy::too_many_arguments, reason = "a text run's place, colour and clip")]
    fn text(&self, s: &SharedString, x: f32, y: f32, color: Hsla, clip: Option<Bounds<Pixels>>, window: &mut Window, cx: &mut App) {
        let (size, line, weight, face) = LANE_TEXT.metrics();
        let mut font = gpui_kit::font(face.family());
        font.weight = weight;
        let run = TextRun { len: s.len(), font, color, background_color: None, underline: None, strikethrough: None };
        let shaped = window.text_system().shape_line(s.clone(), size, &[run], None);
        let origin = self.origin + point(px(x), px(y));
        let paint = |window: &mut Window, cx: &mut App| {
            shaped.paint(origin, line, TextAlign::Left, None, window, cx).ok();
        };
        match clip {
            Some(c) => window.with_content_mask(Some(gpui_kit::ContentMask { bounds: self.at(c) }), |w| paint(w, cx)),
            None => paint(window, cx),
        }
    }
}

const LINE_H: f32 = 14.;

/// The playhead's flag on the ruler: `CAP_W` wide, its point `CAP_H` down on the line.
const CAP_W: f32 = 9.;
const CAP_H: f32 = 9.;

/// The frame grid, drawn in each lane's well inside its edge, so it never crosses a gap between lanes or the ruler.
fn paint_grid(track: &Painter<'_>, s: &LanesScene, grid: &LaneGrid, well: f32, window: &mut Window) {
    let p = track.p;
    let left = s.scroll_x + s.track_left;
    let Some((first, last, step)) = grid.visible(left, left + well) else { return };
    // Each line is its role faded to a set lightness step over the well, so the grid reads the same in every theme: a
    // high-contrast theme's nearly white border would otherwise make it a cage, a light theme's would vanish.
    let faded = |line: Oklch, delta: f32| hsla(line, (delta / (line.l - p.sunken.l).abs().max(0.001)).clamp(0., 1.));
    let minor = faded(p.border, 0.045);
    let major = faded(p.border_strong, 0.12);
    for lane in &s.lanes {
        let (top, height) = (lane.top + 1., lane.height - 2.);
        let mut f = first;
        while f <= last {
            let firm = grid.major_every > 0 && f % grid.major_every == 0;
            let x = (grid.origin_px + f as f32 * grid.frame_px).round();
            track.fill(rect(x, top, 1., height), if firm { major } else { minor }, 0., window);
            f += step;
        }
    }
}

/// The playhead: a 1 px line down the lanes under a flag on the ruler, both on whole pixels.
fn paint_playhead(track: &Painter<'_>, s: &LanesScene, x: f32, window: &mut Window) {
    let accent = track.p.accent.hsla();
    let x = x.round();
    let top = s.ruler_top;
    track.fill(rect(x, top + CAP_H - 2., 1., s.height - top - CAP_H + 2. - s.bottom), accent, 0., window);
    // The flag is centred on the line's pixel: square shoulders, then a point down onto the line.
    let (left, right, mid) = (x + 0.5 - CAP_W / 2., x + 0.5 + CAP_W / 2., x + 0.5);
    let o = track.origin;
    let mut flag = gpui_kit::PathBuilder::fill();
    flag.move_to(o + point(px(left), px(top)));
    flag.line_to(o + point(px(right), px(top)));
    flag.line_to(o + point(px(right), px(top + CAP_H - 4.)));
    flag.line_to(o + point(px(mid), px(top + CAP_H)));
    flag.line_to(o + point(px(left), px(top + CAP_H - 4.)));
    flag.close();
    if let Ok(path) = flag.build() {
        window.paint_path(path, accent);
    }
}

fn paint_scene(s: &LanesScene, grid: Option<&LaneGrid>, origin: gpui_kit::Point<Pixels>, window: &mut Window, cx: &mut App) {
    let p = Theme::get(cx).palette;
    let pt = Painter { origin, p: &p };
    let transparent = hsla(p.card, 0.);
    if s.focus_ring {
        pt.frame(rect(1., 1., s.width - 2., s.height - 2.), transparent, p.accent.hsla(), 2., 4., window);
    }
    let well = if s.well_width > 0. { s.well_width } else { s.track_width };
    for lane in &s.lanes {
        let color = if lane.current { p.fg } else if lane.faint { p.subtle } else { p.muted };
        pt.text(&lane.name, 14., lane.top + 3. + (22. - LINE_H) / 2., color.hsla(), None, window, cx);
        if lane.current {
            pt.fill(rect(6., lane.top + 7., 2., 14.), p.accent.hsla(), 1., window);
        }
        // A recessed well with an edge, so the lanes read in the light theme too.
        pt.frame(rect(s.track_left, lane.top, well, lane.height), p.sunken.hsla(), p.border.hsla(), 1., 4., window);
    }
    // The track: placed on its whole width, scrolled, and cut at the label column and the lanes' right edge.
    let track = pt.scrolled(s.scroll_x);
    let mask = gpui_kit::ContentMask { bounds: pt.at(rect(s.track_left, 0., well + 1., s.height)) };
    window.with_content_mask(Some(mask), |window| {
        // The ruler: frames at a round step, or why there are none.
        if let Some(note) = &s.ruler_note {
            pt.text(note, s.track_left, s.ruler_top + (s.ruler_height - LINE_H) / 2., p.subtle.hsla(), None, window, cx);
        }
        for (x, label) in &s.ruler {
            track.text(label, *x, s.ruler_top, p.subtle.hsla(), None, window, cx);
        }
        if let Some(x) = s.parked {
            // Where the playhead was parked when the drag began: dashed.
            let mut y = s.ruler_top + s.ruler_height;
            while y < s.height - s.bottom {
                track.fill(rect(x.round(), y, 1., 2.), p.subtle.hsla(), 0., window);
                y += 4.;
            }
        }
        if let Some(grid) = grid {
            paint_grid(&track, s, grid, well, window);
        }
        for pill in &s.pills {
            paint_pill(&track, pill, window, cx);
        }
        if let Some(x) = s.playhead {
            paint_playhead(&track, s, x, window);
        }
        if let Some((x, label)) = &s.drop {
            let w = lane_text_width(label, window) + 10.;
            let left = (x.round() - w / 2.).clamp(s.scroll_x + s.track_left + 2., (s.scroll_x + s.width - w - 2.).max(2.));
            track.fill(rect(left, s.ruler_top - 2., w, s.ruler_height), p.accent.hsla(), 3., window);
            track.text(label, left + 5., s.ruler_top - 2. + (s.ruler_height - LINE_H) / 2., p.on_accent.hsla(), None, window, cx);
        }
    });
}

/// The width of the stripe on a pill's frame edge.
const STRIPE: f32 = 3.;

/// The stripe's colour: rose for a problem, faint for a sound that can't play here, else the note's kind (the accent
/// when it has none).
fn stripe_colour(pill: &LanePill, p: &Palette) -> Oklch {
    if pill.problem {
        p.danger
    } else if pill.silent {
        p.subtle
    } else {
        pill.kind.map_or(p.accent, |k| p.kind(k))
    }
}

fn paint_pill(pt: &Painter<'_>, pill: &LanePill, window: &mut Window, cx: &mut App) {
    let p = pt.p;
    let a = if pill.faded { 0.45 } else { 1. };
    let b = rect(pill.x, pill.y, pill.w, pill.h);
    let selected_fill = hsla(p.accent, 0.22 * a);
    let edge = if pill.selected { hsla(p.accent, a) } else { hsla(p.border_strong, a) };
    if pill.read_only {
        let background = if pill.selected { selected_fill } else if pill.hover { hsla(p.hover, a) } else { hsla(p.card, 0.) };
        pt.frame(b, background, edge, 1., 4., window);
        // The xanim's own notes carry their kind's stripe too, fainter: they are the clip's, not the entry's.
        if let Some(k) = pill.kind {
            pt.fill(rect(pill.x, pill.y, STRIPE, pill.h), hsla(p.kind(k), 0.55 * a), 1., window);
        }
    } else {
        let background = if pill.selected { selected_fill } else if pill.hover { hsla(p.border, a) } else { hsla(p.hover, a) };
        pt.frame(b, background, edge, 1., 4., window);
        // The edge on the note's frame: accent, rose for a problem, faint for a sound that can't play here. A note
        // past the last frame carries it on its right, pointing off the end.
        let mark = stripe_colour(pill, p);
        let x = if pill.past_end { pill.x + pill.w - STRIPE } else { pill.x };
        pt.fill(rect(x, pill.y, STRIPE, pill.h), hsla(mark, a), 1., window);
    }
    if let Some(t) = &pill.text {
        let color = if pill.problem { p.danger } else if pill.read_only { p.muted } else { p.fg };
        let clip = rect(pill.x + 7., pill.y, pill.w - 11., pill.h);
        pt.text(t, pill.x + 8., pill.y + (pill.h - LINE_H) / 2., hsla(color, a), Some(clip), window, cx);
    }
}

impl RenderOnce for NoteLanes {
    #[allow(clippy::too_many_lines, reason = "the painter, the pointer and keys, the tip and the menu of one drawn element")]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let key = SharedString::from(format!("{:?}", self.id));
        // Where the lanes were last painted (window coordinates), for the menu opened by a right press.
        let origin: Entity<Cell<gpui_kit::Point<Pixels>>> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{key}-origin"))), cx, |_, _| Cell::new(point(px(0.), px(0.))));
        let tip = self.scene.tip.clone();
        let grid = self.grid;
        let scene = Rc::new(self.scene);
        let scene_for_keys = scene.clone();
        let height = scene.height;
        let (paint_scene_rc, pointer, width_handler) = (scene.clone(), self.on_pointer.clone(), self.on_width.clone());
        let origin_paint = origin.clone();
        let painter = canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let w = f32::from(bounds.size.width);
                if let Some(h) = &width_handler
                    && (w - paint_scene_rc.width).abs() > 0.5
                {
                    let h = h.clone();
                    window.on_next_frame(move |window, cx| h(w, window, cx));
                }
                bounds
            },
            move |bounds: Bounds<Pixels>, bounds2: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                let _ = bounds2;
                origin_paint.read(cx).set(bounds.origin);
                paint_scene(&scene, grid.as_ref(), bounds.origin, window, cx);
                if let Some(handler) = pointer.clone() {
                    let moved = handler.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let local = e.position - bounds.origin;
                        moved(
                            LanesPointer::Move {
                                x: f32::from(local.x),
                                y: f32::from(local.y),
                                shift: e.modifiers.shift,
                                alt: e.modifiers.alt,
                                inside: bounds.contains(&e.position),
                                pressed: e.pressed_button == Some(MouseButton::Left),
                            },
                            window,
                            cx,
                        );
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                            return;
                        }
                        let local = e.position - bounds.origin;
                        handler(LanesPointer::Up { x: f32::from(local.x), y: f32::from(local.y) }, window, cx);
                    });
                }
            },
        )
        .absolute()
        .size_full();
        let focus = self.focus.clone();
        let mut el = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.label)
            .aria_description(self.help.clone())
            .aria_value(self.help)
            .test_support()
            .track_focus(&self.focus)
            .relative()
            .w_full()
            .flex_none()
            .h(px(height))
            .text_color(p.fg.hsla())
            .child(painter);
        if let Some(handler) = self.on_pointer.clone() {
            let right = handler.clone();
            let origin_left = origin.clone();
            el = el
                .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                    focus.focus(window, cx);
                    let at = origin_left.read(cx).get();
                    let local = e.position - at;
                    handler(
                        LanesPointer::Down {
                            x: f32::from(local.x),
                            y: f32::from(local.y),
                            clicks: e.click_count,
                            shift: e.modifiers.shift,
                            alt: e.modifiers.alt,
                        },
                        window,
                        cx,
                    );
                })
                .on_mouse_down(MouseButton::Right, {
                    let origin = origin.clone();
                    move |e, window, cx| {
                        let local = e.position - origin.read(cx).get();
                        right(LanesPointer::Context { x: f32::from(local.x), y: f32::from(local.y) }, window, cx);
                    }
                });
        }
        if let Some(handler) = self.on_wheel.clone() {
            let origin = origin.clone();
            el = el.on_scroll(move |e: &ScrollEvent, window, cx| {
                let d = match e.delta {
                    ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                    ScrollDelta::Lines(l) => (l.x * WHEEL_NOTCH, l.y * WHEEL_NOTCH),
                };
                // A turn of the wheel away from the user is positive; down and right are positive here.
                let x = f32::from((e.position - origin.read(cx).get()).x);
                let wheel = LanesWheel { x, dx: -d.0, dy: -d.1, ctrl: e.modifiers.control, shift: e.modifiers.shift };
                if handler(wheel, window, cx) {
                    cx.stop_propagation();
                }
            });
        }
        if let Some(handler) = self.on_key.clone() {
            el = el.on_key_down(move |e, window, cx| {
                let k = &e.keystroke;
                let key = LaneKey { key: k.key.clone().into(), ctrl: k.modifiers.control, shift: k.modifiers.shift, alt: k.modifiers.alt };
                if handler(&key, window, cx) {
                    cx.stop_propagation();
                }
            });
        }
        if let Some((x, y, tip)) = tip {
            // Just above the pill it names, kept on screen.
            let lines = tip.split('\n').map(|l| div().child(SharedString::from(l.to_owned()))).collect::<Vec<_>>();
            let card = div()
                .occlude()
                .mb(px(4.))
                .px(px(8.))
                .py(px(4.))
                .max_w(px(480.))
                .elevated(Elevation::Popover, cx)
                .text_size(Text::Caption.metrics().0)
                .text_color(p.fg.hsla())
                .children(lines);
            el = el.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .child(deferred(anchored().anchor(Anchor::BottomLeft).snap_to_window_with_margin(px(8.)).child(card))),
            );
        }
        let el: AnyElement = match self.menu.clone() {
            Some(source) => {
                // The keyboard's right-click (Shift+F10, the Menu key) opens the selected note's menu, as a right
                // press on its pill would.
                let (keyed, origin_keys) = (scene_for_keys.clone(), origin.clone());
                let el = el.on_key_down(move |e, window, cx| {
                    if !crate::menu::is_menu_key(&e.keystroke) {
                        return;
                    }
                    let Some(pill) = keyed.pills.iter().find(|p| p.selected) else { return };
                    cx.stop_propagation();
                    let at = origin_keys.read(cx).get() + point(px(pill.x - keyed.scroll_x + (pill.w / 2.).min(20.)), px(pill.y + pill.h / 2.));
                    crate::menu::right_click_at(at, window, cx);
                });
                let origin = origin.clone();
                el.context_menu_with(Rc::new(move |window, cx| {
                    let at = window.mouse_position() - origin.read(cx).get();
                    Rc::new(source(f32::from(at.x), f32::from(at.y), window, cx))
                }))
                .into_any_element()
            }
            None => el.into_any_element(),
        };
        el
    }
}

// ── The handle between a preview and the dock under it ───────────────────────────────────────────────────────────

/// How far either side of its line the handle can be caught.
const ROW_REACH: f32 = 5.;

type SizeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type PlainHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A drag that started on a row splitter: the splitter's key. GPUI hands a drag's moves to every listener for its
/// type, so each splitter answers only its own.
#[derive(Clone)]
struct RowDrag(SharedString);

/// Dragging shows nothing under the pointer; the panes move instead.
struct NoDragPreview;

impl Render for NoDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A horizontal drag handle sizing the pane below it (the notetracks dock under the preview): dragging up makes that
/// pane taller. Lights in the accent colour while hovered. Double-click and the release are the app's to handle.
///
/// # Use when
/// Two panes stacked where the app keeps the lower one's height (and saves it).
/// # Don't use when
/// The panes are side by side: use `Splitter`.
#[derive(IntoElement)]
pub struct RowSplitter {
    id: ElementId,
    height: f32,
    on_resize: Option<SizeHandler>,
    on_release: Option<PlainHandler>,
    on_double: Option<PlainHandler>,
    hairline: bool,
    above: bool,
    label: Option<SharedString>,
}

impl RowSplitter {
    /// `height` is the lower pane's height now.
    pub fn new(id: impl Into<ElementId>, height: f32) -> Self {
        RowSplitter { id: id.into(), height, on_resize: None, on_release: None, on_double: None, hairline: false, above: false, label: None }
    }
    /// Called with the lower pane's new height as the pointer moves (unclamped: the app decides).
    pub fn on_resize(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_resize = Some(Rc::new(handler));
        self
    }
    /// The 8 px strip carries a line at rest (the hairline between two panes of one card); it thickens to 3 px in the
    /// accent colour under the pointer.
    pub fn hairline(mut self) -> Self {
        self.hairline = true;
        self
    }
    /// The handle sizes the pane *above* it: `height` is that pane's, and dragging down makes it taller.
    pub fn sizes_above(mut self) -> Self {
        self.above = true;
        self
    }
    /// The accessible name (default "Resize the notetracks dock").
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// The drag ended.
    pub fn on_release(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_release = Some(Rc::new(handler));
        self
    }
    pub fn on_double_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_double = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for RowSplitter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let key = SharedString::from(format!("{:?}", self.id));
        // The pointer's y and the height at the press (GPUI starts the drag a few pixels later), and whether a press
        // is held, so the release can be told.
        let pressed: Entity<(Pixels, f32, bool)> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{key}-pressed"))), cx, |_, _| (px(0.), 0., false));
        let (height, above) = (self.height, self.above);
        let (down, moved, released) = (pressed.clone(), pressed.clone(), pressed);
        let double = self.on_double.clone();
        let release = self.on_release.clone();
        let mut handle = div()
            .id(self.id)
            .test_support()
            .role(Role::Splitter)
            .aria_label(self.label.unwrap_or_else(|| SharedString::from("Resize the notetracks dock")))
            .aria_value(format!("{height:.0} px"))
            .flex_none()
            .w_full()
            .h(px(ROW_REACH * 2.))
            .relative()
            .occlude()
            .cursor_row_resize()
            .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                down.update(cx, |d, _| *d = (e.position.y, height, true));
                if e.click_count == 2
                    && let Some(double) = &double
                {
                    double(window, cx);
                }
            })
            .on_drag(RowDrag(key.clone()), |_, _, _, cx| cx.new(|_| NoDragPreview))
            .child({
                let (hairline, accent, rest) = (self.hairline, p.accent.hsla(), p.border.hsla());
                div()
                    .id("line")
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(ROW_REACH - 0.5))
                    .h(px(1.))
                    .bg(if hairline { rest } else { gpui_kit::transparent_black() })
                    .hover(move |s| if hairline { s.bg(accent).top(px(ROW_REACH - 1.5)).h(px(3.)) } else { s.bg(accent) })
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, (), window: &mut Window, _: &mut App| {
                        let (released, release) = (released.clone(), release.clone());
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble || !released.read(cx).2 {
                                return;
                            }
                            released.update(cx, |d, _| d.2 = false);
                            if let Some(release) = &release {
                                release(window, cx);
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        if let Some(resize) = self.on_resize {
            let own = key;
            handle = handle.on_drag_move(move |e: &DragMoveEvent<RowDrag>, window, cx| {
                if e.drag(cx).0 != own {
                    return;
                }
                let (pointer, start, _) = *moved.read(cx);
                let travel: f32 = (e.event.position.y - pointer).into();
                resize(if above { start + travel } else { start - travel }, window, cx);
            });
        }
        handle
    }
}

// ── One row of the dock's table ──────────────────────────────────────────────────────────────────────────────────

type PressHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The table's row height, the gap between its columns and the padding either side: the header takes the same, so
/// the columns line up from the header down.
pub const ROW_HEIGHT: f32 = 30.;
pub const ROW_GAP: f32 = 12.;
pub const ROW_PAD: f32 = 14.;

/// The notetracks table's header row: its cells laid out as [`NoteRowFrame`]'s, so each lines up with its column.
///
/// # Use when
/// Apex's notetracks table (app-specific).
#[derive(IntoElement)]
pub struct NoteTableHeader {
    height: f32,
    children: Vec<AnyElement>,
}

impl NoteTableHeader {
    pub fn new(height: f32) -> Self {
        NoteTableHeader { height, children: Vec::new() }
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    /// Cells that are there only sometimes (a column a narrow table drops).
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for NoteTableHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().h(px(self.height)).flex_none().flex().items_center().gap(px(ROW_GAP)).px(px(ROW_PAD)).children(self.children)
    }
}

/// One note's row in the notetracks table: 30 px, a hairline above, hover and selected states, a tooltip (the
/// note's problem), and a right-click menu. A press anywhere in it (its fields included) tells the app first, and
/// the field pressed still gets the press.
///
/// # Use when
/// Apex's notetracks table (app-specific).
#[derive(IntoElement)]
pub struct NoteRowFrame {
    id: ElementId,
    label: SharedString,
    selected: bool,
    tip: Option<SharedString>,
    on_press: Option<PressHandler>,
    menu: Vec<MenuEntry>,
    on_menu: Option<PressHandler>,
    children: Vec<AnyElement>,
}

impl NoteRowFrame {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        NoteRowFrame { id: id.into(), label: label.into(), selected: false, tip: None, on_press: None, menu: Vec::new(), on_menu: None, children: Vec::new() }
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn tooltip(mut self, tip: Option<impl Into<SharedString>>) -> Self {
        self.tip = tip.map(Into::into);
        self
    }
    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }
    /// The right-click menu; `opening` runs on the right press, before it shows.
    pub fn menu(mut self, entries: Vec<MenuEntry>, opening: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.menu = entries;
        self.on_menu = Some(Rc::new(opening));
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    /// Cells that are there only sometimes (a column a narrow table drops).
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for NoteRowFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let hover = p.hover;
        let mut el = div()
            .id(self.id)
            .role(Role::Row)
            .aria_label(self.label)
            .aria_selected(self.selected)
            .test_support()
            .h(px(ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PAD))
            .border_t_1()
            .border_color(p.border.hsla())
            .children(self.children);
        el = if self.selected { el.bg(hsla(p.accent, 0.16)) } else { el.hover(move |s| s.bg(hover.hsla())) };
        if let Some(press) = self.on_press {
            el = el.capture_any_mouse_down(move |e, window, cx| {
                if e.button == MouseButton::Left {
                    press(window, cx);
                }
            });
        }
        if let Some(tip) = self.tip {
            el = el.tooltip(crate::props::tip(tip));
        }
        if let Some(opening) = self.on_menu {
            el = el.on_mouse_down(MouseButton::Right, move |_, window, cx| opening(window, cx));
        }
        if self.menu.is_empty() {
            el.into_any_element()
        } else {
            // Shift+F10 or the Menu key from a field in the row opens the row's menu, as a right-click on the row's
            // blank end (the problem column) would.
            let menu = Rc::new(self.menu);
            el.menu_keys(MenuPoint::FromRight(20.))
                .context_menu(menu.clone())
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_compare_by_value() {
        let a = LanesScene { width: 300., ..Default::default() };
        assert_eq!(a.clone(), a);
    }

    #[test]
    fn the_grid_draws_every_frame_when_frames_are_wide() {
        // Frames 10 px apart from x 100: the track from 135 to 200 shows frames 4 to 10.
        let grid = LaneGrid::new(100., 10., 30);
        assert_eq!(grid.visible(135., 200.), Some((4, 10, 1)));
        // Clamped to the clip.
        assert_eq!(grid.visible(0., 10_000.), Some((0, 30, 1)));
    }

    #[test]
    fn narrow_frames_keep_only_the_firm_lines_then_none() {
        let grid = LaneGrid::new(0., 2., 100);
        assert_eq!(grid.visible(11., 60.), Some((10, 30, 5)), "2 px frames: every fifth, 10 px apart");
        assert_eq!(LaneGrid::new(0., 1., 100).visible(0., 100.), None, "every fifth would be 5 px apart");
        assert_eq!(LaneGrid::new(0., 2., 100).major_every(0).visible(0., 100.), None);
    }

    #[test]
    fn the_grid_draws_nothing_off_the_clip_or_without_frames() {
        assert_eq!(LaneGrid::new(100., 10., 30).visible(500., 600.), None);
        assert_eq!(LaneGrid::default().visible(0., 100.), None);
    }
}

type HeightHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// The dock's body: its children stacked top to bottom, reporting its own height so the app can give the lanes the
/// room the table's whole rows leave (AP-NOTE-08).
///
/// # Use when
/// Apex's notetracks dock (app-specific).
#[derive(IntoElement)]
pub struct DockBody {
    id: ElementId,
    on_height: Option<HeightHandler>,
    children: Vec<AnyElement>,
}

impl DockBody {
    pub fn new(id: impl Into<ElementId>) -> Self {
        DockBody { id: id.into(), on_height: None, children: Vec::new() }
    }
    /// Called (on the next frame) when the body's height changes.
    pub fn on_height(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_height = Some(Rc::new(handler));
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    /// Cells that are there only sometimes (a column a narrow table drops).
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for DockBody {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!("{:?}-height", self.id));
        let last: Entity<Cell<f32>> = window.use_keyed_state(ElementId::from(key), cx, |_, _| Cell::new(-1.));
        let handler = self.on_height;
        let probe = canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                let h = f32::from(bounds.size.height);
                if let Some(handler) = &handler
                    && (last.read(cx).get() - h).abs() > 0.5
                {
                    last.read(cx).set(h);
                    let handler = handler.clone();
                    window.on_next_frame(move |window, cx| handler(h, window, cx));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        div().id(self.id).relative().size_full().flex().flex_col().child(probe).children(self.children)
    }
}

/// A band of fixed height that scrolls its content vertically (the lanes, when the table keeps its rows).
///
/// # Use when
/// Apex's notetracks dock (app-specific).
#[derive(IntoElement)]
pub struct ScrollBand {
    id: ElementId,
    height: f32,
    child: Option<AnyElement>,
}

impl ScrollBand {
    pub fn new(id: impl Into<ElementId>, height: f32) -> Self {
        ScrollBand { id: id.into(), height, child: None }
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.child = Some(child.into_any_element());
        self
    }
}

impl RenderOnce for ScrollBand {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().id(self.id).test_support().h(px(self.height)).flex_none().overflow_y_scroll().children(self.child)
    }
}
