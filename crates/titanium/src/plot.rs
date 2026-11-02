//! A small line plot: polylines with round dots at their keys on a sunken ground, drawn from the theme. The caller
//! gives the lines in pixels of the plot's own box (it learns the box's size when it is laid out). With
//! [`Plot::on_mouse`] it also reports the pointer in those pixels (a press over the plot, then every move with a button
//! held and every release, wherever the pointer is), so the caller can pick and drag its own dots; the plot keeps no
//! state of its own.
//!
//! # Use when
//! A curve or a few of them need showing (an effect graph's channels over time) and a list of numbers is not enough.
//! Not for charts with axes or hover; those need their own component.

use std::rc::Rc;

use gpui_kit::{
    App, Bounds, DispatchPhase, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce,
    Styled as _, Window, canvas, fill, point, px, quad, size,
};

use crate::theme::Theme;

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
#[derive(IntoElement)]
pub struct Plot {
    height: f32,
    lines: Lines,
    mouse: Option<MouseHandler>,
}

impl Plot {
    pub fn new(height: f32, lines: impl Fn(f32, f32) -> Vec<PlotLine> + 'static) -> Self {
        Self { height, lines: Box::new(lines), mouse: None }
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let lines = self.lines;
        let mouse = self.mouse;
        canvas(
            |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox, window: &mut Window, cx: &mut App| {
                if let Some(handler) = &mouse {
                    listen(handler, bounds, &hitbox, window);
                }
                let p = Theme::get(cx).palette;
                window.paint_quad(fill(bounds, p.sunken.hsla()));
                let at = |q: [f32; 2]| point(bounds.origin.x + px(q[0]), bounds.origin.y + px(q[1]));
                for line in lines(f32::from(bounds.size.width), f32::from(bounds.size.height)) {
                    let colour = match line.tone {
                        PlotTone::Accent => p.accent.hsla(),
                        PlotTone::Strong => p.fg.hsla(),
                        PlotTone::Muted => p.muted.hsla(),
                    };
                    let mut path = gpui_kit::PathBuilder::stroke(px(1.0));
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
        .w_full()
        .h(px(self.height))
    }
}
