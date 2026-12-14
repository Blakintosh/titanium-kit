//! Modeless tool windows (Project analysis, Export2Rust): `open_tool_window` and the `ToolShell` anatomy, which is
//! the dialog anatomy in a window of its own: header (title, subtitle), body, footer with the status on the left
//! and the buttons on the right.

use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, Entity, IntoElement, ParentElement, Pixels, Render, RenderOnce, SharedString,
    Styled, Task, Window, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};

use crate::theme::{Fg, Theme};
use crate::tokens::{Space, Text};

/// Opens a resizable tool window of `width` × `height` (never below `min`), centred on the primary display.
///
/// The window opens asynchronously, as `gpui_kit::open_window` does: the task resolves once it is open, and dropping
/// the task before then cancels the window. `.detach_and_log_err(cx)` it when nothing needs the result.
pub fn open_tool_window<V: Render>(
    title: impl Into<SharedString>,
    (width, height): (f32, f32),
    min: (f32, f32),
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<V>)>> {
    open_tool_window_at(title, (width, height), min, None, cx, build)
}

/// [`open_tool_window`] with an origin: the window's top-left in logical screen px, as [`origin_of`] reported it when
/// the window was last closed. `None` centres it on the primary display. An origin that would leave the window off
/// every display (a monitor unplugged since) is brought back on to the nearest one ([`clamp_origin`]).
pub fn open_tool_window_at<V: Render>(
    title: impl Into<SharedString>,
    (width, height): (f32, f32),
    min: (f32, f32),
    origin: Option<(f32, f32)>,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<V>)>> {
    let title = title.into();
    let mut options: WindowOptions = crate::shell::base_window_options();
    if let Some(bar) = options.titlebar.as_mut() {
        bar.title = Some(title);
    }
    let displays: Vec<Bounds<Pixels>> = cx.displays().iter().map(|d| d.visible_bounds()).collect();
    options.window_bounds = Some(WindowBounds::Windowed(match origin {
        Some(wanted) if !displays.is_empty() => {
            let (x, y) = clamp_origin(wanted, (width, height), &displays);
            Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
        }
        _ => Bounds::centered(None, size(px(width), px(height)), cx),
    }));
    options.window_min_size = Some(size(px(min.0), px(min.1)));
    gpui_kit::open_window(options, cx, build)
}

/// Where `window`'s top-left is, in logical screen px: what to save and give back to [`open_tool_window_at`].
pub fn origin_of(window: &Window) -> (f32, f32) {
    let origin = window.bounds().origin;
    (origin.x.into(), origin.y.into())
}

/// `origin` moved the least that puts a `size` window's title bar (its top 32 px, and at least 48 px of its width)
/// on one of the `displays` (work areas, logical px). Unchanged when it is already there.
pub fn clamp_origin(origin: (f32, f32), size: (f32, f32), displays: &[Bounds<Pixels>]) -> (f32, f32) {
    const BAR: f32 = 32.;
    const GRAB: f32 = 48.;
    let on_screen = |d: &Bounds<Pixels>| {
        let (l, t, r, b) = (f32::from(d.left()), f32::from(d.top()), f32::from(d.right()), f32::from(d.bottom()));
        origin.0 + size.0 > l + GRAB && origin.0 < r - GRAB && origin.1 >= t && origin.1 + BAR <= b
    };
    if displays.iter().any(on_screen) {
        return origin;
    }
    // The display nearest the window's top-left corner takes it: slid in until the window fits, or is flush top-left.
    let distance = |d: &Bounds<Pixels>| {
        let (cx, cy) = (origin.0.clamp(f32::from(d.left()), f32::from(d.right())), origin.1.clamp(f32::from(d.top()), f32::from(d.bottom())));
        (cx - origin.0).powi(2) + (cy - origin.1).powi(2)
    };
    let Some(d) = displays.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))) else { return origin };
    let (l, t, r, b) = (f32::from(d.left()), f32::from(d.top()), f32::from(d.right()), f32::from(d.bottom()));
    let x = origin.0.min(r - size.0).max(l);
    let y = origin.1.min(b - size.1.min(b - t)).max(t);
    (x, y)
}

/// Opens a borderless window of `width` × `height`, centred on the primary display: no title bar, no frame, no
/// buttons, not resizable or minimisable or movable, and not taking the keyboard. For a splash picture shown while
/// the app starts; the app closes it (`window.remove_window()`).
pub fn open_splash_window<V: Render>(
    (width, height): (f32, f32),
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<V>)>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(height)), cx))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::Normal,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_min_size: Some(size(px(width), px(height))),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, build)
}

/// The frame of a tool window.
///
/// # Use when
/// A modeless window that does one job beside the main window.
/// # Don't use when
/// A short form that blocks until done: use a `Dialog`.
/// # Example
/// ```ignore
/// ToolShell::new("Project analysis").subtitle("Castle · 1 warning").body(list).status(text).button(close)
/// ```
#[derive(IntoElement)]
pub struct ToolShell {
    title: SharedString,
    subtitle: Option<SharedString>,
    body: Option<AnyElement>,
    status: Option<AnyElement>,
    buttons: Vec<AnyElement>,
}

impl ToolShell {
    pub fn new(title: impl Into<SharedString>) -> Self {
        ToolShell { title: title.into(), subtitle: None, body: None, status: None, buttons: Vec::new() }
    }
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        let subtitle = subtitle.into();
        self.subtitle = (!subtitle.is_empty()).then_some(subtitle);
        self
    }
    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body = Some(body.into_any_element());
        self
    }
    /// The footer's left side: a status line, a progress line, or an error.
    pub fn status(mut self, status: impl IntoElement) -> Self {
        self.status = Some(status.into_any_element());
        self
    }
    /// A footer button, in order (primary first).
    pub fn button(mut self, button: impl IntoElement) -> Self {
        self.buttons.push(button.into_any_element());
        self
    }
}

impl RenderOnce for ToolShell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let content = div()
                .flex()
                .items_center()
                .gap(Space::S2.px())
                .pl(px(2.))
                .text_color(p.muted.hsla())
                .child(crate::mark::mark(crate::mark::MarkSize::Small, cx))
                .child(crate::primitives::text(Text::Caption, self.title.clone()).fg(Fg::Muted));
        let bar = crate::shell::classic_bar(p, content, window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.overlay.hsla())
            .text_color(p.fg.hsla())
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(Space::S6.px())
                    .pt(Space::S3.px())
                    .pb(Space::S4.px())
                    .child(crate::primitives::text(Text::Title, self.title))
                    .children(self.subtitle.map(|s| crate::primitives::text(Text::Body, s).fg(Fg::Muted).truncate())),
            )
            .child(div().flex().flex_col().flex_1().min_h_0().px(Space::S6.px()).children(self.body))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(Space::S2.px())
                    .mt(Space::S4.px())
                    .px(Space::S6.px())
                    .py(Space::S4.px())
                    .border_t_1()
                    .border_color(p.border.hsla())
                    .child(div().flex().items_center().flex_1().min_w_0().gap(Space::S3.px()).children(self.status))
                    .children(self.buttons),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(l: f32, t: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(l), px(t)), size: size(px(w), px(h)) }
    }

    #[test]
    fn an_origin_on_a_display_is_kept() {
        let displays = [screen(0., 0., 1920., 1040.)];
        assert_eq!(clamp_origin((300., 200.), (400., 300.), &displays), (300., 200.));
        // Hanging off the right edge but with 48 px of the title bar still on the display.
        assert_eq!(clamp_origin((1850., 100.), (400., 300.), &displays), (1850., 100.));
    }

    #[test]
    fn an_origin_on_an_unplugged_display_comes_back_to_the_nearest_one() {
        let displays = [screen(0., 0., 1920., 1040.)];
        // The second monitor was to the right.
        assert_eq!(clamp_origin((2500., 100.), (400., 300.), &displays), (1520., 100.));
        // And one above.
        assert_eq!(clamp_origin((100., -900.), (400., 300.), &displays), (100., 0.));
    }

    #[test]
    fn the_nearest_of_two_displays_wins() {
        let displays = [screen(0., 0., 1000., 800.), screen(1000., 0., 1000., 800.)];
        assert_eq!(clamp_origin((1200., 100.), (300., 200.), &displays), (1200., 100.));
        assert_eq!(clamp_origin((4000., 100.), (300., 200.), &displays), (1700., 100.));
    }

    #[test]
    fn a_window_taller_than_the_display_sits_at_its_top() {
        let displays = [screen(0., 0., 800., 600.)];
        assert_eq!(clamp_origin((0., 5000.), (400., 900.), &displays), (0., 0.));
    }
}
