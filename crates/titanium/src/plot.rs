//! A small line plot: polylines with round dots at their keys on a sunken ground, drawn from the theme. The caller
//! gives the lines in pixels of the plot's own box (it learns the box's size when it is laid out); nothing here is
//! interactive.
//!
//! # Use when
//! A curve or a few of them need showing (an effect graph's channels over time) and a list of numbers is not enough.
//! Not for charts with axes or hover; those need their own component.

use gpui_kit::{App, Bounds, IntoElement, Pixels, RenderOnce, Styled as _, Window, canvas, fill, point, px, quad, size};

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

/// The plot element: full width, `height` pixels tall; `lines` is called with the box's width and height each paint.
#[derive(IntoElement)]
pub struct Plot {
    height: f32,
    lines: Lines,
}

impl Plot {
    pub fn new(height: f32, lines: impl Fn(f32, f32) -> Vec<PlotLine> + 'static) -> Self {
        Self { height, lines: Box::new(lines) }
    }
}

impl RenderOnce for Plot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let lines = self.lines;
        canvas(
            |_: Bounds<Pixels>, _: &mut Window, _: &mut App| (),
            move |bounds: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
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
