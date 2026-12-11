//! [`NoteStrip`]: the notetrack strip under an anim preview's frame slider (Apex, app-specific). Two lanes, the
//! xanim's own notes ("From anim") over its GDT entry's ("GDT"); each note a tick on its frame.
//!
//! The geometry (columns, hit test, the note before or after a frame, the accessible description) is plain functions,
//! tested without a window. The element keeps its hover, tip and drag between frames itself; the frame and the notes
//! are the app's. Playback redraws cost one pass over the columns: they are laid out again only when the notes, the
//! last frame or the width change.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    Anchor, App, Bounds, Context, DispatchPhase, ElementId, Entity, FocusHandle, Hitbox, HitboxBehavior, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels,
    Render, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, TextAlign,
    TextRun, Window, anchored, canvas, deferred, div, fill, point, px, quad, size,
};

use crate::theme::{Palette, Theme};
use crate::elevation::{Elevate as _, Elevation};
use crate::tokens::Text;

/// Each lane's height.
pub const LANE_HEIGHT: f32 = 13.;
/// The gap between the two lanes.
pub const LANE_GAP: f32 = 2.;
/// The strip's height: two lanes and the gap.
pub const STRIP_HEIGHT: f32 = LANE_HEIGHT * 2. + LANE_GAP;
/// How far either side of a column a press or hover still finds it.
pub const HIT_SLOP: f32 = 12.;
/// Ticks this close (px) share one column.
pub const CLUSTER_SLOP: f32 = 7.;
const TICK_WIDTH: f32 = 2.;
/// The lane names sit this far left of the strip, in the gutter.
const LABEL_GAP: f32 = 8.;
/// A name is drawn beside its column only with at least this much room before the next one.
const MIN_LABEL_ROOM: f32 = 24.;
const TEXT_STYLE: Text = Text::Micro;
const TIP_DELAY: Duration = Duration::from_millis(500);
/// From one column's tip to the next it shows at once, as Windows does between neighbouring tips.
const TIP_BETWEEN: Duration = Duration::from_millis(300);

/// What the strip says when there are no notes.
pub const EMPTY_TEXT: &str = "No notes in this xanim or its GDT entry";

/// Which lane a note is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StripLane {
    /// Exported in the xanim (the top lane).
    FromAnim,
    /// The GDT entry's own notes (the bottom lane).
    Gdt,
}

impl StripLane {
    fn index(self) -> usize {
        match self {
            StripLane::FromAnim => 0,
            StripLane::Gdt => 1,
        }
    }

    /// The lane's top edge in the strip.
    pub fn top(self) -> f32 {
        self.index() as f32 * (LANE_HEIGHT + LANE_GAP)
    }

    fn name(self) -> SharedString {
        SharedString::new_static(match self {
            StripLane::FromAnim => "From anim",
            StripLane::Gdt => "GDT",
        })
    }
}

/// One note on the strip.
#[derive(Clone, Debug, PartialEq)]
pub struct StripNote {
    pub frame: i32,
    pub lane: StripLane,
    pub name: SharedString,
    /// A sound the preview can't play: drawn hollow.
    pub silent: bool,
    /// The note in words (its tip line and what a screen reader hears): "fire  ·  frame 7  ·  exported in the xanim".
    pub describe: SharedString,
}

/// A column of notes drawn at one x in one lane.
#[derive(Clone, Debug, PartialEq)]
pub struct StripColumn {
    pub x: f32,
    pub lane: StripLane,
    /// Indices into the notes, by frame.
    pub notes: Vec<usize>,
    /// Where the next column in this lane starts (the strip's end for the last): the room for this one's name.
    pub next_x: f32,
    /// The first note's name, with "+N" for the rest.
    pub label: SharedString,
    /// Every note in it is a silent sound: drawn hollow.
    pub silent: bool,
}

/// Where `frame` sits across a strip `width` wide.
pub fn strip_x(frame: f64, last_frame: i32, width: f32) -> f32 {
    if last_frame > 0 { ((frame / f64::from(last_frame)).clamp(0., 1.) * f64::from(width)) as f32 } else { 0. }
}

/// The frame under `x` (unrounded).
pub fn strip_frame_at(x: f32, last_frame: i32, width: f32) -> f64 {
    if last_frame > 0 && width > 0. { (f64::from(x) / f64::from(width)).clamp(0., 1.) * f64::from(last_frame) } else { 0. }
}

/// The notes as columns: per lane (From anim first), by frame, ticks within [`CLUSTER_SLOP`] px of a column's first
/// sharing it.
pub fn strip_columns(notes: &[StripNote], last_frame: i32, width: f32) -> Vec<StripColumn> {
    let mut columns: Vec<StripColumn> = Vec::new();
    for lane in [StripLane::FromAnim, StripLane::Gdt] {
        let mut order: Vec<usize> = (0..notes.len()).filter(|&i| notes[i].lane == lane).collect();
        order.sort_by_key(|&i| notes[i].frame);
        let start = columns.len();
        for i in order {
            let x = strip_x(f64::from(notes[i].frame), last_frame, width);
            if let Some(open) = columns[start..].last_mut()
                && x - open.x <= CLUSTER_SLOP
            {
                open.notes.push(i);
                continue;
            }
            if let Some(open) = columns[start..].last_mut() {
                open.next_x = x;
            }
            columns.push(StripColumn { x, lane, notes: vec![i], next_x: width, label: SharedString::default(), silent: false });
        }
        if let Some(open) = columns[start..].last_mut() {
            open.next_x = width;
        }
    }
    for c in &mut columns {
        let first = &notes[c.notes[0]].name;
        c.label = if c.notes.len() > 1 { format!("{first} +{}", c.notes.len() - 1).into() } else { first.clone() };
        c.silent = c.notes.iter().all(|&i| notes[i].silent);
    }
    columns
}

/// The column nearest `(x, y)` within [`HIT_SLOP`] px either side, the lane under the pointer first (the other lane's
/// column answers only when it is [`HIT_SLOP`] px nearer).
pub fn strip_hit(columns: &[StripColumn], x: f32, y: f32) -> Option<usize> {
    let lane = if y < StripLane::Gdt.top() - LANE_GAP / 2. { StripLane::FromAnim } else { StripLane::Gdt };
    let mut best = None;
    let mut best_distance = f32::MAX;
    for (i, c) in columns.iter().enumerate() {
        let d = (c.x - x).abs();
        let weighted = if c.lane == lane { d } else { d + HIT_SLOP };
        if d <= HIT_SLOP && weighted < best_distance {
            best = Some(i);
            best_distance = weighted;
        }
    }
    best
}

/// The note before (`forward` false) or after `frame`: the latest one before it or the earliest one after it.
pub fn strip_neighbour(notes: &[StripNote], frame: i32, forward: bool) -> Option<usize> {
    let candidates = notes.iter().enumerate().filter(|(_, n)| if forward { n.frame > frame } else { n.frame < frame });
    if forward {
        candidates.min_by_key(|(i, n)| (n.frame, *i)).map(|(i, _)| i)
    } else {
        candidates.min_by_key(|(i, n)| (std::cmp::Reverse(n.frame), *i)).map(|(i, _)| i)
    }
}

/// Where Ctrl+← / Ctrl+→ go from `frame`: the neighbouring note and the frame to seek to (a note past the end goes
/// to the last frame, and isn't gone to again from there).
pub fn strip_step(notes: &[StripNote], last_frame: i32, frame: f64, forward: bool) -> Option<(usize, f64)> {
    let next = strip_neighbour(notes, frame.round() as i32, forward)?;
    let at = notes[next].frame;
    if forward && frame >= f64::from(last_frame) && at > last_frame {
        return None;
    }
    Some((next, f64::from(at.min(last_frame))))
}

/// The strip's accessible description: how many notes, and the one at the playhead or the nearest.
pub fn strip_description(notes: &[StripNote], frame: f64) -> String {
    let frame = frame.round() as i64;
    let Some(nearest) = notes.iter().min_by_key(|n| (i64::from(n.frame) - frame).abs()) else {
        return EMPTY_TEXT.to_owned();
    };
    let count = if notes.len() == 1 { "1 note".to_owned() } else { format!("{} notes", notes.len()) };
    let at = if i64::from(nearest.frame) == frame { "At the playhead" } else { "Nearest" };
    format!("{count}. {at}: {}", nearest.describe)
}

// ── The element ──────────────────────────────────────────────────────────────────────────────────────────────────

type FrameHandler = Rc<dyn Fn(f64, &mut Window, &mut App)>;
type PlainHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the strip keeps between frames.
struct StripState {
    notes: Rc<[StripNote]>,
    last_frame: i32,
    width: f32,
    /// The notes or the last frame changed: lay the columns out again at the next paint.
    stale: bool,
    columns: Rc<Vec<StripColumn>>,
    hover: Option<usize>,
    tip_open: bool,
    tip_task: Option<Task<()>>,
    tip_closed_at: Option<Instant>,
    dragging: bool,
    /// The description and the rounded frame it was written for.
    description: Option<(i64, SharedString)>,
}

impl StripState {
    fn set_input(&mut self, notes: Rc<[StripNote]>, last_frame: i32) {
        let same = Rc::ptr_eq(&self.notes, &notes) || *self.notes == *notes;
        if same && self.last_frame == last_frame {
            return;
        }
        if !same {
            self.description = None;
        }
        self.notes = notes;
        self.last_frame = last_frame;
        self.stale = true;
        self.hover = None;
        self.close_tip();
    }

    fn layout(&mut self, width: f32) -> Rc<Vec<StripColumn>> {
        if self.stale || (width - self.width).abs() > 0.01 {
            self.columns = Rc::new(strip_columns(&self.notes, self.last_frame, width));
            if self.width != width {
                self.hover = None;
            }
            self.width = width;
            self.stale = false;
        }
        self.columns.clone()
    }

    fn description(&mut self, frame: f64) -> SharedString {
        let key = frame.round() as i64;
        match &self.description {
            Some((k, d)) if *k == key => d.clone(),
            _ => {
                let d: SharedString = strip_description(&self.notes, frame).into();
                self.description = Some((key, d.clone()));
                d
            }
        }
    }

    fn close_tip(&mut self) {
        self.tip_task = None;
        if self.tip_open {
            self.tip_open = false;
            self.tip_closed_at = Some(Instant::now());
        }
    }

    fn set_hover(&mut self, hit: Option<usize>, cx: &mut Context<Self>) {
        if hit == self.hover {
            return;
        }
        self.hover = hit;
        let was_open = self.tip_open;
        self.close_tip();
        cx.notify();
        if hit.is_none() || self.dragging {
            return;
        }
        if was_open || self.tip_closed_at.is_some_and(|t| t.elapsed() < TIP_BETWEEN) {
            self.tip_open = true;
            return;
        }
        self.tip_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TIP_DELAY).await;
            this.update(cx, |s, cx| {
                if s.hover.is_some() && !s.dragging {
                    s.tip_open = true;
                    cx.notify();
                }
            })
            .ok();
        }));
    }
}

/// The notetrack strip under an anim preview's frame slider: two lanes, "From anim" over "GDT", their names in the
/// gutter left of the strip (keep 72 px free there). Each note is a tick on its frame: solid when it plays or isn't a
/// sound, hollow for a silent sound. Ticks within a few px share a column named "+N"; names draw only where they fit,
/// and hovering names everything in the column, just above it, after the tooltip delay.
///
/// Keys and pointer: a press on a note seeks to its frame, a press elsewhere to the frame under it, and the drag
/// scrubs (each note answers within 12 px either side). With focus, Ctrl+← / Ctrl+→ go to the previous / next note
/// and name it. Plain ← → are the parent's (they step a frame everywhere in the preview).
///
/// # Use when
/// Apex's anim preview (app-specific).
/// # Don't use when
/// The notes are edited: that is `NoteLanes`. Plain marks under a slider are `SliderMarks`.
/// # Example
/// ```ignore
/// NoteStrip::new("anim-notes", last_frame, frame, notes)
///     .on_seek(|f, w, cx| …).on_scrub(|f, w, cx| …).on_scrub_start(|w, cx| …).on_scrub_end(|w, cx| …)
/// ```
#[derive(IntoElement)]
pub struct NoteStrip {
    id: ElementId,
    last_frame: i32,
    frame: f64,
    notes: Rc<[StripNote]>,
    on_seek: Option<FrameHandler>,
    on_scrub: Option<FrameHandler>,
    on_scrub_start: Option<PlainHandler>,
    on_scrub_end: Option<PlainHandler>,
}

impl NoteStrip {
    /// `notes` in any order; pass an `Rc<[StripNote]>` kept by the app to skip even comparing them each frame.
    pub fn new(id: impl Into<ElementId>, last_frame: i32, frame: f64, notes: impl Into<Rc<[StripNote]>>) -> Self {
        NoteStrip { id: id.into(), last_frame, frame, notes: notes.into(), on_seek: None, on_scrub: None, on_scrub_start: None, on_scrub_end: None }
    }

    /// A press on a note or elsewhere, or Ctrl+← / Ctrl+→: go to this frame.
    pub fn on_seek(mut self, handler: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_seek = Some(Rc::new(handler));
        self
    }

    /// The drag moved to this (whole) frame.
    pub fn on_scrub(mut self, handler: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_scrub = Some(Rc::new(handler));
        self
    }

    /// A press began a scrub (before its seek).
    pub fn on_scrub_start(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_scrub_start = Some(Rc::new(handler));
        self
    }

    /// The press ended.
    pub fn on_scrub_end(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_scrub_end = Some(Rc::new(handler));
        self
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w.max(0.)), px(h.max(0.))))
}

/// One line in the strip's text style, shaped (GPUI keeps shaped lines between frames).
fn shape(s: &SharedString, color: Hsla, window: &Window) -> gpui_kit::ShapedLine {
    let (size, _, weight, face) = TEXT_STYLE.metrics();
    let mut font = gpui_kit::font(face.family());
    font.weight = weight;
    let run = TextRun { len: s.len(), font, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(s.clone(), size, &[run], None)
}

/// What one paint draws.
struct Frame<'a> {
    origin: gpui_kit::Point<Pixels>,
    width: f32,
    columns: &'a [StripColumn],
    hover: Option<usize>,
    playhead: f32,
    empty: bool,
    focus_ring: bool,
}

fn paint_strip(f: &Frame<'_>, p: &Palette, window: &mut Window, cx: &mut App) {
    let at = |b: Bounds<Pixels>| Bounds::new(f.origin + b.origin, b.size);
    let line = TEXT_STYLE.metrics().1;
    let line_h = f32::from(line);
    let text = |s: &gpui_kit::ShapedLine, x: f32, y: f32, window: &mut Window, cx: &mut App| {
        s.paint(f.origin + point(px(x), px(y)), line, TextAlign::Left, None, window, cx).ok();
    };
    let (faint, dim) = (p.subtle.hsla(), p.muted.hsla());
    for lane in [StripLane::FromAnim, StripLane::Gdt] {
        let top = lane.top();
        window.paint_quad(fill(at(rect(0., (top + LANE_HEIGHT).round() - 1., f.width, 1.)), p.border.hsla()));
        // Each lane says what it holds in the gutter left of the strip, so the ticks keep the frames to themselves.
        let name = shape(&lane.name(), faint, window);
        text(&name, -LABEL_GAP - f32::from(name.width), top + (LANE_HEIGHT - line_h) / 2., window, cx);
    }
    if f.focus_ring {
        let edge = p.accent.hsla();
        window.paint_quad(quad(at(rect(-4., -2., f.width + 8., STRIP_HEIGHT + 3.)), px(3.), p.card.with_alpha(0.).hsla(), px(1.), edge, gpui_kit::BorderStyle::default()));
    }
    if f.empty {
        let empty = shape(&SharedString::new_static(EMPTY_TEXT), faint, window);
        let x = ((f.width - f32::from(empty.width)) / 2.).max(0.);
        text(&empty, x, (STRIP_HEIGHT - line_h) / 2., window, cx);
        return;
    }
    if let Some(c) = f.hover.and_then(|h| f.columns.get(h)) {
        window.paint_quad(fill(at(rect(c.x.round() - 5., c.lane.top(), 10., LANE_HEIGHT)), p.hover.hsla()).corner_radii(px(2.)));
    }
    // The playhead under the ticks, so a tick it sits on stays visible.
    window.paint_quad(fill(at(rect(f.playhead.round(), 0., 1., STRIP_HEIGHT)), p.accent.hsla()));
    for c in f.columns {
        let left = (c.x - TICK_WIDTH / 2.).round();
        let top = c.lane.top() + 2.;
        let h = LANE_HEIGHT - 4.;
        // Two encodings only: the lane says where a note comes from; solid or hollow, whether it can be heard.
        if c.silent {
            window.paint_quad(quad(at(rect(left - 1., top, TICK_WIDTH + 2., h)), px(0.), p.card.with_alpha(0.).hsla(), px(1.), dim, gpui_kit::BorderStyle::default()));
        } else {
            window.paint_quad(fill(at(rect(left, top, TICK_WIDTH, h)), dim));
        }
        // The name beside the column, only where it fits before the next column in this lane (unshaped otherwise).
        let text_left = left + TICK_WIDTH + 4.;
        let room = c.next_x - text_left - 4.;
        if room < MIN_LABEL_ROOM {
            continue;
        }
        let label = shape(&c.label, faint, window);
        if f32::from(label.width) <= room {
            text(&label, text_left, c.lane.top() + (LANE_HEIGHT - line_h) / 2., window, cx);
        }
    }
}

/// The handlers one paint registers for the pointer.
#[derive(Clone)]
struct Pointer {
    state: Entity<StripState>,
    focus: FocusHandle,
    last_frame: i32,
    on_seek: Option<FrameHandler>,
    on_scrub: Option<FrameHandler>,
    on_scrub_start: Option<PlainHandler>,
    on_scrub_end: Option<PlainHandler>,
}

impl Pointer {
    fn listen(self, bounds: Bounds<Pixels>, hitbox: Hitbox, columns: Rc<Vec<StripColumn>>, window: &mut Window) {
        let width = f32::from(bounds.size.width);
        let local = move |pos: gpui_kit::Point<Pixels>| {
            let l = pos - bounds.origin;
            (f32::from(l.x), f32::from(l.y))
        };
        let (down, moved, up) = (self.clone(), self.clone(), self);
        let (down_hit, down_cols) = (hitbox.clone(), columns.clone());
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left || !down_hit.is_hovered(window) || down.last_frame <= 0 {
                return;
            }
            down.focus.focus(window, cx);
            let (x, y) = local(e.position);
            let notes = down.state.update(cx, |s, cx| {
                s.close_tip();
                s.dragging = true;
                cx.notify();
                s.notes.clone()
            });
            // On a note: its frame. Elsewhere: the frame under the pointer, and the drag scrubs from there.
            let frame = match strip_hit(&down_cols, x, y) {
                Some(c) => f64::from(notes[down_cols[c].notes[0]].frame.min(down.last_frame)),
                None => strip_frame_at(x, down.last_frame, width).round(),
            };
            if let Some(h) = &down.on_scrub_start {
                h(window, cx);
            }
            if let Some(h) = &down.on_seek {
                h(frame, window, cx);
            }
        });
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let (x, y) = local(e.position);
            if moved.state.read(cx).dragging {
                if let Some(h) = &moved.on_scrub {
                    h(strip_frame_at(x, moved.last_frame, width).round(), window, cx);
                }
                return;
            }
            let hit = if hitbox.is_hovered(window) { strip_hit(&columns, x, y) } else { None };
            if moved.state.read(cx).hover != hit {
                moved.state.update(cx, |s, cx| s.set_hover(hit, cx));
            }
        });
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left || !up.state.read(cx).dragging {
                return;
            }
            up.state.update(cx, |s, cx| {
                s.dragging = false;
                cx.notify();
            });
            if let Some(h) = &up.on_scrub_end {
                h(window, cx);
            }
        });
    }
}

/// The hover tip: every note in the column, one per line, just above it.
fn tip(column: &StripColumn, notes: &[StripNote], p: &Palette, cx: &App) -> gpui_kit::Div {
    let lines = column.notes.iter().map(|&i| div().child(notes[i].describe.clone()));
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
    div()
        .absolute()
        .left(px(column.x.round() - 8.))
        .top(px(column.lane.top() - 4.))
        .child(deferred(anchored().anchor(Anchor::BottomLeft).snap_to_window_with_margin(px(8.)).child(card)))
}

impl RenderOnce for NoteStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| StripState {
            notes: Rc::from(Vec::new()),
            last_frame: 0,
            width: 0.,
            stale: true,
            columns: Rc::new(Vec::new()),
            hover: None,
            tip_open: false,
            tip_task: None,
            tip_closed_at: None,
            dragging: false,
            description: None,
        });
        let focus = crate::focus::handle(&self.id, true, window, cx);
        let (frame, last_frame) = (self.frame, self.last_frame);
        let description = state.update(cx, |s, _| {
            s.set_input(self.notes.clone(), last_frame);
            s.description(frame)
        });
        let pointer = Pointer {
            state: state.clone(),
            focus: focus.clone(),
            last_frame,
            on_seek: self.on_seek.clone(),
            on_scrub: self.on_scrub.clone(),
            on_scrub_start: self.on_scrub_start,
            on_scrub_end: self.on_scrub_end,
        };
        let paint_state = state.clone();
        let paint_focus = focus.clone();
        let painter = canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                let columns = paint_state.update(cx, |s, _| s.layout(f32::from(bounds.size.width)));
                (window.insert_hitbox(bounds, HitboxBehavior::Normal), columns, paint_state)
            },
            move |bounds: Bounds<Pixels>, (hitbox, columns, state): (Hitbox, Rc<Vec<StripColumn>>, Entity<StripState>), window: &mut Window, cx: &mut App| {
                let width = f32::from(bounds.size.width);
                let s = state.read(cx);
                let f = Frame {
                    origin: bounds.origin,
                    width,
                    columns: &columns,
                    hover: s.hover,
                    playhead: strip_x(frame, last_frame, width),
                    empty: s.notes.is_empty(),
                    focus_ring: paint_focus.is_focused(window) && window.last_input_was_keyboard(),
                };
                let p = Theme::get(cx).palette;
                paint_strip(&f, &p, window, cx);
                pointer.listen(bounds, hitbox, columns.clone(), window);
            },
        )
        .absolute()
        .size_full();
        let key_state = state.clone();
        let seek = self.on_seek;
        let mut el = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label("Notetracks")
            .aria_description(description)
            .test_support()
            .track_focus(&focus)
            .relative()
            .w_full()
            .flex_none()
            .h(px(STRIP_HEIGHT))
            .child(painter)
            .on_key_down(move |e, window, cx| {
                let k = &e.keystroke;
                let m = &k.modifiers;
                if !m.control || m.shift || m.alt || m.platform || !matches!(k.key.as_str(), "left" | "right") {
                    return;
                }
                cx.stop_propagation();
                let forward = k.key == "right";
                let (notes, columns) = {
                    let s = key_state.read(cx);
                    (s.notes.clone(), s.columns.clone())
                };
                let Some((note, to)) = strip_step(&notes, last_frame, frame, forward) else {
                    return;
                };
                if let Some(h) = &seek {
                    h(to, window, cx);
                }
                // Name what it landed on, as hovering would.
                let column = columns.iter().position(|c| c.notes.contains(&note));
                key_state.update(cx, |s, cx| {
                    s.hover = None;
                    s.set_hover(column, cx);
                });
            });
        let s = state.read(cx);
        if s.tip_open
            && let Some(c) = s.hover.and_then(|h| s.columns.get(h))
        {
            el = el.child(tip(c, &s.notes, &p, cx));
        }
        el
    }
}

// ── Story ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The story's strip, with its own frame.
struct StripDemo {
    frame: f64,
}

fn demo_notes() -> Vec<StripNote> {
    let note = |frame: i32, lane: StripLane, name: &'static str, silent: bool| {
        let source = if lane == StripLane::FromAnim { "exported in the xanim" } else { "in the GDT entry" };
        let sound = if silent { "  ·  sound not found" } else { "" };
        StripNote { frame, lane, name: name.into(), silent, describe: format!("{name}  ·  frame {frame}  ·  {source}{sound}").into() }
    };
    vec![
        note(0, StripLane::FromAnim, "start", false),
        note(7, StripLane::FromAnim, "fire", false),
        note(8, StripLane::FromAnim, "shell_eject", false),
        note(9, StripLane::FromAnim, "rechamber", false),
        note(30, StripLane::FromAnim, "end", false),
        note(4, StripLane::Gdt, "wpn_fire_plr", false),
        note(15, StripLane::Gdt, "wpn_mag_out", true),
        note(22, StripLane::Gdt, "wpn_mag_in", true),
        note(22, StripLane::Gdt, "wpn_mag_tap", true),
    ]
}

impl Render for StripDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        let (seek, scrub) = (me.clone(), me);
        div()
            .w(px(560.))
            .pl(px(72.))
            .py(px(16.))
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(
                NoteStrip::new("story-note-strip", 30, self.frame, demo_notes())
                    .on_seek(move |f, _, cx| {
                        seek.update(cx, |d, cx| {
                            d.frame = f;
                            cx.notify();
                        })
                        .ok();
                    })
                    .on_scrub(move |f, _, cx| {
                        scrub.update(cx, |d, cx| {
                            d.frame = f;
                            cx.notify();
                        })
                        .ok();
                    }),
            )
            .child(NoteStrip::new("story-note-strip-empty", 30, 0., Vec::new()))
    }
}

/// The lanes story's scene: `frames` frames across a 560 px pane, two lanes of notes and the playhead at `playhead`.
fn lanes_scene(frames: u32, playhead: u32) -> (crate::notes::LanesScene, crate::notes::LaneGrid) {
    use crate::notes::{LaneBand, LaneGrid, LanePill, LanesScene};
    const LABELS: [&str; 7] = ["0", "20", "40", "60", "80", "100", "120"];
    let (width, left, top) = (560., 96., 26.);
    let track = width - left - 12.;
    let frame_px = track / frames as f32;
    let x = |f: u32| left + f as f32 * frame_px;
    let step = if frames > 40 { 20 } else { 5 };
    let ruler = (0..=frames / step)
        .filter_map(|i| {
            let f = i * step;
            let label = if step == 20 { LABELS.get(i as usize).copied() } else { ["0", "5", "10", "15", "20", "25", "30"].get(i as usize).copied() };
            label.map(|l| (x(f), SharedString::new_static(l)))
        })
        .collect();
    let pill = |key: &'static str, f: u32, lane: f32, w: f32, read_only: bool, kind| LanePill {
        key: key.into(),
        x: x(f),
        y: lane + 4.,
        w,
        h: 20.,
        text: Some(key.into()),
        read_only,
        kind: Some(kind),
        selected: key == "fire",
        ..LanePill::default()
    };
    let lanes = vec![
        LaneBand { name: "From anim".into(), top, height: 28., faint: true, ..LaneBand::default() },
        LaneBand { name: "GDT".into(), top: top + 32., height: 28., ..LaneBand::default() },
    ];
    let pills = vec![
        pill("start", 0, top, 44., true, crate::theme::Kind::A),
        pill("fire", frames / 4, top, 40., true, crate::theme::Kind::B),
        pill("wpn_fire_plr", frames / 4 + 1, top + 32., 96., false, crate::theme::Kind::C),
        pill("wpn_mag_out", frames * 2 / 3, top + 32., 88., false, crate::theme::Kind::D),
    ];
    let scene = LanesScene {
        width,
        height: top + 64. + 6.,
        track_left: left,
        track_width: track,
        ruler_top: 4.,
        ruler_height: 18.,
        bottom: 6.,
        ruler,
        lanes,
        pills,
        playhead: Some(x(playhead)),
        ..LanesScene::default()
    };
    (scene, LaneGrid::new(left, frame_px, frames))
}

/// Stories: notes in both lanes, a "+N" column, silent ticks, and the empty strip; the dock's lanes with their frame
/// grid (every frame, then only every fifth when frames are narrow) and the playhead.
pub fn stories() -> crate::story::Stories {
    vec![
        crate::story::Story {
            name: "notes/strip",
            render: |window, cx| window.use_keyed_state("story-note-strip-demo", cx, |_, _| StripDemo { frame: 8. }).into_any_element(),
        },
        crate::story::Story {
            name: "notes/lanes",
            render: |window, cx| {
                let focus = window.use_keyed_state("story-note-lanes-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
                let lanes = |id: &'static str, frames: u32, playhead: u32| {
                    let (scene, grid) = lanes_scene(frames, playhead);
                    crate::notes::NoteLanes::new(id, "Notetracks timeline", "", scene, &focus).grid(grid)
                };
                div()
                    .w(px(560.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(lanes("story-note-lanes", 30, 11))
                    .child(lanes("story-note-lanes-long", 120, 70))
                    .into_any_element()
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(frame: i32, lane: StripLane, name: &str, silent: bool) -> StripNote {
        StripNote { frame, lane, name: SharedString::from(name.to_owned()), silent, describe: SharedString::from(format!("{name} at {frame}")) }
    }

    fn notes() -> Vec<StripNote> {
        vec![
            n(10, StripLane::FromAnim, "b", false),
            n(0, StripLane::FromAnim, "a", false),
            n(11, StripLane::FromAnim, "c", true),
            n(50, StripLane::Gdt, "d", true),
            n(50, StripLane::Gdt, "e", true),
            n(100, StripLane::Gdt, "f", false),
        ]
    }

    #[test]
    fn x_and_frame_map_across_the_width() {
        assert_eq!(strip_x(50., 100, 200.), 100.);
        assert_eq!(strip_x(150., 100, 200.), 200.);
        assert_eq!(strip_x(5., 0, 200.), 0.);
        assert_eq!(strip_frame_at(100., 100, 200.), 50.);
        assert_eq!(strip_frame_at(-5., 100, 200.), 0.);
        assert_eq!(strip_frame_at(10., 100, 0.), 0.);
    }

    #[test]
    fn columns_group_close_ticks_per_lane() {
        let notes = notes();
        // 2 px a frame: frames 10 and 11 are 2 px apart and share a column.
        let cols = strip_columns(&notes, 100, 200.);
        assert_eq!(cols.len(), 4);
        assert_eq!((cols[0].lane, cols[0].notes.clone(), cols[0].x, cols[0].next_x), (StripLane::FromAnim, vec![1], 0., 20.));
        assert_eq!(cols[1].notes, vec![0, 2]);
        assert_eq!(cols[1].label.as_ref(), "b +1");
        assert!(!cols[1].silent, "one plays, so the column is solid");
        assert_eq!(cols[1].next_x, 200.);
        assert_eq!((cols[2].lane, cols[2].label.as_ref(), cols[2].silent, cols[2].next_x), (StripLane::Gdt, "d +1", true, 200.));
        assert_eq!(cols[3].label.as_ref(), "f");
        // Wide enough that frames 10 and 11 are 7.2 px apart: two columns.
        assert_eq!(strip_columns(&notes, 100, 720.).len(), 5);
    }

    #[test]
    fn columns_slop_is_measured_from_the_column_start() {
        // 1 px a frame: 0, 5, 10 → 0 and 5 share; 10 is 10 px from the column's x.
        let notes = vec![n(0, StripLane::Gdt, "a", false), n(5, StripLane::Gdt, "b", false), n(10, StripLane::Gdt, "c", false)];
        let cols = strip_columns(&notes, 100, 100.);
        assert_eq!(cols.iter().map(|c| c.notes.len()).collect::<Vec<_>>(), vec![2, 1]);
    }

    #[test]
    fn hit_prefers_the_lane_under_the_pointer() {
        let cols = strip_columns(&notes(), 100, 200.);
        // Over the top lane at x 100: the GDT column at 100 is the only one near.
        assert_eq!(strip_hit(&cols, 100., 5.), Some(2));
        // Top lane at x 15: "b" at 20 (5 px) wins.
        assert_eq!(strip_hit(&cols, 15., 5.), Some(1));
        // A lane column 8 px away still beats the other lane's 1 px away (1 + 12).
        let cols = strip_columns(&[n(0, StripLane::FromAnim, "a", false), n(18, StripLane::Gdt, "b", false)], 100, 100.);
        assert_eq!(strip_hit(&cols, 10., 20.), Some(1));
        assert_eq!(strip_hit(&cols, 10., 5.), Some(0));
        assert_eq!(strip_hit(&cols, 17., 5.), Some(1), "the lane's column is out of reach; the other lane's answers");
        assert_eq!(strip_hit(&cols, 40., 5.), None, "beyond the slop");
    }

    #[test]
    fn neighbours_are_the_notes_before_and_after() {
        let notes = notes();
        assert_eq!(strip_neighbour(&notes, 10, true), Some(2));
        assert_eq!(strip_neighbour(&notes, 10, false), Some(1));
        assert_eq!(strip_neighbour(&notes, 50, true), Some(5));
        assert_eq!(strip_neighbour(&notes, 60, false), Some(3), "the first of two on one frame");
        assert_eq!(strip_neighbour(&notes, 100, true), None);
        assert_eq!(strip_neighbour(&notes, 0, false), None);
    }

    #[test]
    fn steps_stop_at_the_last_frame() {
        let notes = vec![n(5, StripLane::Gdt, "a", false), n(40, StripLane::Gdt, "past", false)];
        assert_eq!(strip_step(&notes, 30, 5.4, true), Some((1, 30.)), "a note past the end goes to the last frame");
        assert_eq!(strip_step(&notes, 30, 30., true), None, "and isn't gone to again");
        assert_eq!(strip_step(&notes, 30, 30., false), Some((0, 5.)));
    }

    #[test]
    fn description_names_the_note_at_or_nearest_the_playhead() {
        let notes = notes();
        assert_eq!(strip_description(&notes, 10.2), "6 notes. At the playhead: b at 10");
        assert_eq!(strip_description(&notes, 40.), "6 notes. Nearest: d at 50");
        assert_eq!(strip_description(&notes[..1], 0.), "1 note. Nearest: b at 10");
        assert_eq!(strip_description(&[], 0.), EMPTY_TEXT);
    }
}
