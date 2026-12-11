//! A small line plot: polylines with round dots at their keys on a sunken ground, drawn from the theme. The caller
//! gives the lines in pixels of the plot's own box (it learns the box's size when it is laid out). With
//! [`Plot::on_mouse`] it also reports the pointer in those pixels (a press over the plot, then every move with a button
//! held and every release, wherever the pointer is), so the caller can pick and drag its own dots; the plot keeps no
//! state of its own.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, DispatchPhase, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, RenderOnce, Styled as _, Window, canvas, div, fill, point, px, quad, size,
};

use crate::theme::Theme;
use crate::tokens::Radius;

/// Which palette colour a line takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotTone {
    Accent,
    Strong,
    Muted,
}

/// A round dot on a line: its centre in plot pixels, its radius, and whether it is the picked one (drawn a pixel larger, in the accent colour).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotDot {
    pub centre: [f32; 2],
    pub radius: f32,
    pub picked: bool,
}

/// One polyline (points in plot pixels, origin at the plot's top left) and its dots.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotLine {
    pub tone: PlotTone,
    pub points: Vec<[f32; 2]>,
    pub dots: Vec<PlotDot>,
}

type Lines = Box<dyn Fn(f32, f32) -> Vec<PlotLine>>;

/// What the pointer did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotMouseKind {
    /// A button went down over the plot.
    Down,
    /// The pointer moved with a button held (anywhere in the window).
    Drag,
    /// A button came up (anywhere in the window).
    Up,
}

/// A pointer event in the plot's own pixels (origin at its top left; a drag or release may lie outside the box).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotMouse {
    pub kind: PlotMouseKind,
    pub button: MouseButton,
    pub pos: [f32; 2],
    /// The plot's width and height when the event came.
    pub size: [f32; 2],
    pub shift: bool,
    pub control: bool,
}

type MouseHandler = Rc<dyn Fn(PlotMouse, &mut Window, &mut App)>;

/// The plot element: full width, `height` pixels tall; `lines` is called with the box's width and height each paint.
/// It sits in a recessed frame ([`Plot::framed`]); the box the lines are given is the inside of that frame, a pixel
/// in from each edge. [`Plot::grid_lines`] adds horizontal reference hairlines and [`Plot::fill_under`] a faint fill
/// from each line down to the bottom edge.
///
/// # Use when
/// A curve or a few of them need showing (an effect graph's channels over time, a LOD falloff) and a list of numbers
/// is not enough.
/// # Don't use when
/// The chart needs axes, labels or hover: that is its own component. One value's place in a range: a bounded
/// `ScrubNumber` or a `Slider` shows it.
/// # Example
/// ```ignore
/// Plot::new(96., |w, h| vec![PlotLine { tone: PlotTone::Accent, points: vec![[0., h], [w, 0.]], dots: Vec::new() }])
///     .grid_lines(3)
///     .fill_under(true)
/// ```
#[derive(IntoElement)]
pub struct Plot {
    height: f32,
    lines: Lines,
    mouse: Option<MouseHandler>,
    grid_lines: usize,
    fill_under: bool,
    framed: bool,
}

impl Plot {
    pub fn new(height: f32, lines: impl Fn(f32, f32) -> Vec<PlotLine> + 'static) -> Self {
        Self { height, lines: Box::new(lines), mouse: None, grid_lines: 0, fill_under: false, framed: true }
    }

    /// Draws `count` evenly spaced horizontal reference hairlines inside the plot (none by default): 3 marks the
    /// quarters.
    #[must_use]
    pub fn grid_lines(mut self, count: usize) -> Self {
        self.grid_lines = count;
        self
    }

    /// Fills the area under each line, down to the plot's bottom edge, with a faint tint of the line's colour (off by
    /// default). A contrast theme draws the lines alone.
    #[must_use]
    pub fn fill_under(mut self, fill: bool) -> Self {
        self.fill_under = fill;
        self
    }

    /// The recessed frame around the plot: a hairline rim, rounded corners and the well's inner shadow (on by
    /// default). Off, the plot is its bare sunken ground, for a caller that frames it itself.
    #[must_use]
    pub fn framed(mut self, framed: bool) -> Self {
        self.framed = framed;
        self
    }

    /// Reports the pointer: [`PlotMouseKind::Down`] for a press over the plot, then `Drag` for every move with a button held and `Up` for every
    /// release, wherever they land (the caller decides what a drag it did not start means). A press and release in one frame both arrive.
    #[must_use]
    pub fn on_mouse(mut self, handler: impl Fn(PlotMouse, &mut Window, &mut App) + 'static) -> Self {
        self.mouse = Some(Rc::new(handler));
        self
    }
}

fn listen(handler: &MouseHandler, bounds: Bounds<Pixels>, hitbox: &gpui_kit::Hitbox, window: &mut Window) {
    let at = move |p: gpui_kit::Point<Pixels>| [f32::from(p.x - bounds.origin.x), f32::from(p.y - bounds.origin.y)];
    let box_size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
    {
        let (handler, hitbox) = (handler.clone(), hitbox.clone());
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                let m = PlotMouse { kind: PlotMouseKind::Down, button: e.button, pos: at(e.position), size: box_size, shift: e.modifiers.shift, control: e.modifiers.control };
                handler(m, window, cx);
            }
        });
    }
    {
        let handler = handler.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && let Some(button) = e.pressed_button
            {
                let m = PlotMouse { kind: PlotMouseKind::Drag, button, pos: at(e.position), size: box_size, shift: e.modifiers.shift, control: e.modifiers.control };
                handler(m, window, cx);
            }
        });
    }
    let handler = handler.clone();
    window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture {
            let m = PlotMouse { kind: PlotMouseKind::Up, button: e.button, pos: at(e.position), size: box_size, shift: e.modifiers.shift, control: e.modifiers.control };
            handler(m, window, cx);
        }
    });
}

impl RenderOnce for Plot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let lines = self.lines;
        let mouse = self.mouse;
        let grid_lines = self.grid_lines;
        // A translucent tint has no system colour to stand on: a contrast theme gets the lines alone.
        let fill_under = self.fill_under && !crate::theme::forced_colors(cx);
        let rim = crate::elevation::pane_rim(cx);
        let ground = Theme::get(cx).palette.sunken.hsla();
        let plot = canvas(
            |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox, window: &mut Window, cx: &mut App| {
                if let Some(handler) = &mouse {
                    listen(handler, bounds, &hitbox, window);
                }
                let p = Theme::get(cx).palette;
                let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let at = |q: [f32; 2]| point(bounds.origin.x + px(q[0]), bounds.origin.y + px(q[1]));
                // The reference lines go under the curves, each on a whole pixel.
                for i in 1..=grid_lines {
                    let y = (height * i as f32 / (grid_lines + 1) as f32).round();
                    window.paint_quad(fill(Bounds::new(at([0., y]), size(bounds.size.width, px(1.))), rim));
                }
                for line in lines(width, height) {
                    let colour = match line.tone {
                        PlotTone::Accent => p.accent.hsla(),
                        PlotTone::Strong => p.fg.hsla(),
                        PlotTone::Muted => p.muted.hsla(),
                    };
                    if fill_under
                        && let (Some(first), Some(last)) = (line.points.first(), line.points.last())
                        && line.points.len() > 1
                    {
                        let mut area = gpui_kit::PathBuilder::fill();
                        area.move_to(at([first[0], height]));
                        for q in &line.points {
                            area.line_to(at(*q));
                        }
                        area.line_to(at([last[0], height]));
                        area.close();
                        if let Ok(area) = area.build() {
                            window.paint_path(area, colour.alpha(0.14));
                        }
                    }
                    let mut path = gpui_kit::PathBuilder::stroke(px(1.5));
                    for (i, q) in line.points.iter().enumerate() {
                        if i == 0 { path.move_to(at(*q)) } else { path.line_to(at(*q)) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, colour);
                    }
                    for d in &line.dots {
                        let r = if d.picked { d.radius + 1.0 } else { d.radius };
                        let b = Bounds::new(at([d.centre[0] - r, d.centre[1] - r]), size(px(r * 2.0), px(r * 2.0)));
                        let fill_colour = if d.picked { p.accent.hsla() } else { colour };
                        window.paint_quad(quad(b, px(r), fill_colour, 0.0, gpui_kit::transparent_black(), gpui_kit::BorderStyle::default()));
                    }
                }
            },
        )
        .size_full();
        // The ground is the box's own fill, so the frame's inner shadow and rounded corners are not painted over.
        div()
            .w_full()
            .h(px(self.height))
            .bg(ground)
            .when(self.framed, |d| {
                d.rounded(Radius::Sm.px()).border_1().border_color(rim).overflow_hidden().shadow(crate::elevation::recessed(cx))
            })
            .child(plot)
    }
}
