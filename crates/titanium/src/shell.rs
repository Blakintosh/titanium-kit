//! L3 shell pieces: `TitleBar`, `Toolbar`, `StatusBar`, `Card`, and the resizable `VerticalSplit`.

use gpui_kit::base::{ElementExt as _, ResizableState, resizable_panel};
use crate::resize_handle::v_resizable;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, DragMoveEvent, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton,
    Bounds, ParentElement, Pixels, Render, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, TestSupportExt as _,
    Window, WindowOptions, div, px,
};

use crate::controls::ProgressLine;
use crate::theme::Theme;
use crate::tokens::{Radius, Space};

/// Window options for a Titanium window: our own title bar, Mica-friendly background.
/// The main window's options. With `mica` the window asks Windows for the Mica backdrop (only pass it when
/// Windows will grant it, so the window never shows as black glass; see `Theme::set_backdrop`).
pub fn window_options(mica: bool, placement: Option<WindowPlacement>, cx: &App) -> WindowOptions {
    window_options_sized(mica, placement, MIN_WINDOW, None, cx)
}

/// [`window_options`] for an app with its own smallest size, and a first-run size it opens at, centred, when there is
/// no saved `placement` (cut down to fit the display, so a small screen is never opened onto). A saved size below
/// `min` is ignored, as a bad one.
pub fn window_options_sized(
    mica: bool,
    placement: Option<WindowPlacement>,
    min: (f32, f32),
    first_run: Option<(f32, f32)>,
    cx: &App,
) -> WindowOptions {
    let mut options = base_window_options();
    if mica {
        options.window_background = gpui_kit::WindowBackgroundAppearance::MicaBackdrop;
    }
    options.window_min_size = Some(gpui_kit::size(px(min.0), px(min.1)));
    let displays: Vec<Bounds<Pixels>> = cx.displays().iter().map(|d| d.visible_bounds()).collect();
    options.window_bounds = placement.and_then(|p| restore_bounds(p, min, &displays)).or_else(|| {
        let screen = displays.first()?;
        let (w, h) = first_run_size(first_run?, min, screen);
        Some(gpui_kit::WindowBounds::Windowed(Bounds::centered(None, gpui_kit::size(px(w), px(h)), cx)))
    });
    options
}

/// The size a first run opens at: `wanted`, cut down to fit `screen` but never below `min`.
pub fn first_run_size(wanted: (f32, f32), min: (f32, f32), screen: &Bounds<Pixels>) -> (f32, f32) {
    let (sw, sh) = (f32::from(screen.size.width), f32::from(screen.size.height));
    (wanted.0.min(sw).max(min.0), wanted.1.min(sh).max(min.1))
}

/// The smallest the main window goes, as in the C# app.
pub const MIN_WINDOW: (f32, f32) = (880., 520.);

/// Where the main window was, as the settings file keeps it (`WindowWidth`, `WindowHeight`, `WindowX`, `WindowY`,
/// `WindowMaximized`), in GPUI's logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowPlacement {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
    pub maximized: bool,
}

/// Where `window` is now. A maximized window reports the size and place it restores to (BB-SET-09).
pub fn placement(window: &Window) -> WindowPlacement {
    let (bounds, maximized) = match window.window_bounds() {
        gpui_kit::WindowBounds::Windowed(b) => (b, false),
        gpui_kit::WindowBounds::Maximized(b) | gpui_kit::WindowBounds::Fullscreen(b) => (b, true),
    };
    WindowPlacement {
        width: f64::from(f32::from(bounds.size.width)),
        height: f64::from(f32::from(bounds.size.height)),
        x: f64::from(f32::from(bounds.origin.x)),
        y: f64::from(f32::from(bounds.origin.y)),
        maximized,
    }
}

/// Where to reopen (BB-SET-09): the saved size if it's at least the minimum; the saved place only where the title
/// bar could still be grabbed (a point just inside its top-left) on some display, otherwise centred on the first
/// display; maximized if it closed maximized. `None` leaves it to Windows.
fn restore_bounds(p: WindowPlacement, min: (f32, f32), displays: &[Bounds<Pixels>]) -> Option<gpui_kit::WindowBounds> {
    #[allow(clippy::cast_possible_truncation)]
    let (w, h, x, y) = (p.width as f32, p.height as f32, p.x as f32, p.y as f32);
    if w < min.0 || h < min.1 || !w.is_finite() || !h.is_finite() {
        return None;
    }
    let size = gpui_kit::size(px(w), px(h));
    let grab = gpui_kit::point(px(x + 120.), px(y + 16.));
    let origin = if x.is_finite() && y.is_finite() && displays.iter().any(|d| d.contains(&grab)) {
        gpui_kit::point(px(x), px(y))
    } else {
        let screen = displays.first()?;
        gpui_kit::point(screen.center().x - size.width / 2., screen.center().y - size.height / 2.)
    };
    let bounds = Bounds { origin, size };
    Some(if p.maximized { gpui_kit::WindowBounds::Maximized(bounds) } else { gpui_kit::WindowBounds::Windowed(bounds) })
}

#[cfg(test)]
mod caption_tests {
    use super::*;

    #[test]
    fn ap_shell_19_the_middle_caption_button_follows_the_window_state() {
        assert_eq!(caption_tips(false), ["Minimize", "Maximize", "Close"]);
        assert_eq!(caption_tips(true), ["Minimize", "Restore down", "Close"]);
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    fn screen(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: gpui_kit::point(px(x), px(y)), size: gpui_kit::size(px(w), px(h)) }
    }

    fn at(x: f64, y: f64) -> WindowPlacement {
        WindowPlacement { width: 1200., height: 800., x, y, maximized: false }
    }

    fn origin(b: Option<gpui_kit::WindowBounds>) -> (f32, f32) {
        let Some(gpui_kit::WindowBounds::Windowed(b) | gpui_kit::WindowBounds::Maximized(b)) = b else { return (f32::NAN, f32::NAN) };
        (f32::from(b.origin.x), f32::from(b.origin.y))
    }

    #[test]
    fn bb_set_09_restores_where_the_title_bar_can_be_grabbed() {
        let one = [screen(0., 0., 1920., 1040.)];
        assert_eq!(origin(restore_bounds(at(300., 200.), MIN_WINDOW, &one)), (300., 200.));
        // A monitor left of the primary has negative coordinates and is still a place to restore to.
        let two = [screen(0., 0., 1920., 1040.), screen(-1600., 0., 1600., 860.)];
        assert_eq!(origin(restore_bounds(at(-1500., 100.), MIN_WINDOW, &two)), (-1500., 100.));
    }

    #[test]
    fn bb_set_09_centres_when_the_saved_place_is_gone() {
        // The monitor it was on has been unplugged: centred on what's left.
        let one = [screen(0., 0., 1920., 1040.)];
        assert_eq!(origin(restore_bounds(at(-1500., 100.), MIN_WINDOW, &one)), (360., 120.));
        // Only the very edge visible isn't enough to grab it.
        assert_eq!(origin(restore_bounds(at(1900., 100.), MIN_WINDOW, &one)), (360., 120.));
    }

    #[test]
    fn an_app_can_have_its_own_smallest_size_and_first_run_size() {
        let one = [screen(0., 0., 1920., 1040.)];
        // 1200 x 800 saved is below an app minimum of 1300 x 700 on width: ignored.
        assert!(restore_bounds(at(100., 100.), (1300., 700.), &one).is_none());
        assert!(restore_bounds(at(100., 100.), (1100., 640.), &one).is_some());
        // A first run opens at the wanted size, cut down to the screen, never below the minimum.
        assert_eq!(first_run_size((1600., 1000.), (1100., 640.), &one[0]), (1600., 1000.));
        assert_eq!(first_run_size((1600., 1000.), (1100., 640.), &screen(0., 0., 1366., 728.)), (1366., 728.));
        assert_eq!(first_run_size((1600., 1000.), (1100., 640.), &screen(0., 0., 1000., 600.)), (1100., 640.));
    }

    #[test]
    fn bb_set_09_keeps_maximized_and_ignores_impossible_sizes() {
        let one = [screen(0., 0., 1920., 1040.)];
        let max = WindowPlacement { maximized: true, ..at(100., 100.) };
        assert!(matches!(restore_bounds(max, MIN_WINDOW, &one), Some(gpui_kit::WindowBounds::Maximized(_))));
        assert!(restore_bounds(WindowPlacement { width: 300., ..at(100., 100.) }, MIN_WINDOW, &one).is_none());
        assert!(restore_bounds(WindowPlacement { height: f64::NAN, ..at(100., 100.) }, MIN_WINDOW, &one).is_none());
    }
}

/// The 32 px title bar: app mark, menus, then right-aligned slots, with caption buttons drawn by the platform
/// layer. The drag region is everything that isn't a control.
#[derive(IntoElement, Default)]
pub struct TitleBar {
    left: Vec<AnyElement>,
    right: Vec<AnyElement>,
    center: Option<AnyElement>,
    caption: Option<f32>,
}

impl TitleBar {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn left(mut self, child: impl IntoElement) -> Self {
        self.left.push(child.into_any_element());
        self
    }
    /// A control at the right end, before the caption buttons. A press on it is a click, never a window drag.
    pub fn right(mut self, child: impl IntoElement) -> Self {
        self.right.push(child.into_any_element());
        self
    }
    /// One control centred on the window's width (a [`crate::titlebar_parts::SearchTrigger`]), not on the room left
    /// between the left and right slots. A press on it is a click, never a window drag; the bar either side of it still
    /// drags. When the window is too narrow for it to sit clear of the left and right slots, it narrows, then gives way.
    pub fn center(mut self, child: impl IntoElement) -> Self {
        self.center = Some(child.into_any_element());
        self
    }
    /// A bar `size` px high with its own `size` x `size` caption buttons, whose tooltips and names follow the window's
    /// state ([`caption_tips`]), in place of Kit's 34 px ones. Windows draws them as caption buttons (Snap layouts
    /// and double-click on the bar still work).
    pub fn caption(mut self, size: f32) -> Self {
        self.caption = Some(size);
        self
    }
}

/// A title bar control, kept out of the drag region behind it: without this Windows takes a press on it for a window
/// drag and the click never arrives (as `TopRow` does for its trailing controls).
fn occlude(child: AnyElement) -> AnyElement {
    div().flex().flex_none().occlude().child(child).into_any_element()
}

/// The words on the caption buttons, as tooltip and accessible name: the middle one follows the window's state
/// (AP-SHELL-19).
pub fn caption_tips(maximized: bool) -> [&'static str; 3] {
    ["Minimize", if maximized { "Restore down" } else { "Maximize" }, "Close"]
}

/// Windows' own red under the pointer on Close, and its press.
const CAPTION_CLOSE: (f32, f32, f32) = (232. / 255., 17. / 255., 35. / 255.);
const CAPTION_CLOSE_PRESS: (f32, f32, f32) = (241. / 255., 112. / 255., 122. / 255.);

/// What a caption button does when assistive technology invokes it: minimize, maximize or restore, close.
fn caption_action(index: usize, window: &mut Window) {
    match index {
        0 => window.minimize_window(),
        1 => window.zoom_window(),
        _ => window.remove_window(),
    }
}

fn caption_button(index: usize, size: f32, maximized: bool, cx: &mut App) -> AnyElement {
    use gpui_kit::{Hsla, Rgba, WindowControlArea};
    let p = Theme::get(cx).palette;
    let tip = SharedString::from(caption_tips(maximized)[index]);
    let area = [WindowControlArea::Min, WindowControlArea::Max, WindowControlArea::Close][index];
    let rgb = |c: (f32, f32, f32)| Hsla::from(Rgba { r: c.0, g: c.1, b: c.2, a: 1. });
    let (hover_bg, press_bg, hover_fg) = if index == 2 {
        (rgb(CAPTION_CLOSE), rgb(CAPTION_CLOSE_PRESS), gpui_kit::white())
    } else {
        (p.hover.hsla(), p.border.hsla(), p.fg.hsla())
    };
    let ink = p.muted.hsla();
    // The glyph, drawn: a bar, a square, two squares, a cross.
    let mark: AnyElement = match (index, maximized) {
        (0, _) => div().w(px(10.)).h(px(1.)).bg(ink).into_any_element(),
        (1, false) => div().size(px(9.)).border_1().border_color(ink).into_any_element(),
        (1, true) => div()
            .relative()
            .size(px(10.))
            .child(div().absolute().right_0().top_0().size(px(7.)).border_1().border_color(ink))
            .child(div().absolute().left_0().bottom_0().size(px(7.)).border_1().border_color(ink).bg(p.base.hsla()))
            .into_any_element(),
        _ => div().text_color(ink).child(crate::icon::Icon::Close.xsmall()).into_any_element(),
    };
    div()
        .id(SharedString::from(format!("caption-{}", ["minimize", "maximize", "close"][index])))
        .role(Role::Button)
        .aria_label(tip.clone())
        .test_support()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(size))
        .h(px(size))
        .window_control_area(area)
        // The pointer reaches these through Windows' hit test (caption buttons); assistive technology gets Invoke.
        .on_a11y_action(gpui_kit::AccessibleAction::Click, move |_, window, _| caption_action(index, window))
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .active(move |s| s.bg(press_bg))
        .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
        .child(mark)
        .into_any_element()
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        if let Some(size) = self.caption {
            let maximized = window.is_maximized();
            let buttons: Vec<AnyElement> = if cfg!(target_os = "windows") {
                (0..3).map(|i| caption_button(i, size, maximized, cx)).collect()
            } else {
                Vec::new()
            };
            return div()
                .id("title-bar")
                .flex()
                .flex_none()
                .items_center()
                .w_full()
                .h(px(size))
                .bg(p.base.hsla())
                .child(
                    div()
                        .id("bar")
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .h_full()
                        .gap(px(2.))
                        .pl(px(2.))
                        .window_control_area(gpui_kit::WindowControlArea::Drag)
                        .child(div().ml(px(6.)).mr(px(8.)).text_color(p.fg.hsla()).child(crate::mark::mark(crate::mark::MarkSize::Small, cx)))
                        .children(self.left)
                        .child(gap_with_center(self.center, window, cx))
                        .children(self.right.into_iter().map(occlude)),
                )
                .children(buttons)
                .into_any_element();
        }
        let content = div()
            .flex()
            .items_center()
            .w_full()
            .h_full()
            .gap(px(2.))
            .pl(px(2.))
            .child(div().ml(px(6.)).mr(px(8.)).text_color(p.fg.hsla()).child(crate::mark::mark(crate::mark::MarkSize::Small, cx)))
            .children(self.left)
            .child(gap_with_center(self.center, window, cx))
            .children(self.right.into_iter().map(occlude));
        classic_bar(p, content, window, cx)
    }
}

/// The narrowest the centre slot gets before its control gives way, and the room kept clear each side of it.
const CENTER_MIN: f32 = 120.;
const CENTER_CLEAR: f32 = 12.;

/// The room the centre slot has: centred on the window's middle `mid`, inside the free gap `from`..`to` between the left
/// and right slots, less `CENTER_CLEAR` each side. `None` when that is under `CENTER_MIN`.
pub(crate) fn center_room(mid: f32, from: f32, to: f32) -> Option<(f32, f32)> {
    let half = (mid - from).min(to - mid) - CENTER_CLEAR;
    (half * 2. >= CENTER_MIN).then_some((mid - half, half * 2.))
}

/// The free gap between the bar's left and right slots, and the centre control in it. The gap reports where it was
/// drawn; the control is laid over it centred on the window, from where the gap was last frame, so it never moves the
/// slots either side of it.
fn gap_with_center(center: Option<AnyElement>, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(center) = center else { return div().flex_1().into_any_element() };
    let gap: Entity<Option<(f32, f32)>> = window.use_keyed_state("title-bar-center", cx, |_, _| None);
    let mid = f32::from(window.viewport_size().width) / 2.;
    let slot = (*gap.read(cx)).and_then(|(from, to)| center_room(mid, from, to).map(|room| (from, room)));
    let record = gap.clone();
    div()
        .relative()
        .flex_1()
        .h_full()
        .min_w_0()
        .on_prepaint(move |bounds, _, cx| {
            let now = Some((f32::from(bounds.left()), f32::from(bounds.right())));
            record.update(cx, |g, cx| {
                if *g != now {
                    *g = now;
                    cx.notify();
                }
            });
        })
        .children(slot.map(|(from, (left, width))| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(left - from))
                .w(px(width))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(div().flex().min_w_0().occlude().child(center))
        }))
        .into_any_element()
}

/// The caption buttons' names: "Minimize", "Maximize" (or "Restore"), "Close", in the order they are drawn.
pub fn caption_labels(maximized: bool) -> [&'static str; 3] {
    ["Minimize", if maximized { "Restore" } else { "Maximize" }, "Close"]
}

/// The window options every Titanium window starts from: a transparent client-drawn title bar that the app owns the
/// dragging of (the bar moves the window itself and handles its double click).
pub fn base_window_options() -> WindowOptions {
    WindowOptions {
        titlebar: Some(gpui_kit::TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(gpui_kit::point(px(9.), px(9.))) }),
        app_owns_titlebar_drag: true,
        ..Default::default()
    }
}

/// Width of one of the 34 px bar's caption buttons.
const CAPTION_WIDTH: f32 = 34.;

/// The bar with its 34 px caption buttons: the content takes the room, the buttons sit at the right end.
pub(crate) fn classic_bar(p: crate::theme::Palette, content: gpui_kit::Div, window: &mut Window, cx: &mut App) -> AnyElement {
    use gpui_kit::MouseButton;
    let moving = window.use_state(cx, |_, _| false);
    let drag = |down: bool| {
        let moving = moving.clone();
        move |_: &gpui_kit::MouseDownEvent, _: &mut Window, cx: &mut App| moving.update(cx, |m, _| *m = down)
    };
    let supported = window.window_controls();
    let maximized = window.is_maximized();
    let buttons: Vec<AnyElement> = if cfg!(target_os = "windows") {
        let mut v = Vec::new();
        if supported.minimize {
            v.push(control(0, maximized, &p, cx));
        }
        if supported.maximize {
            v.push(control(1, maximized, &p, cx));
        }
        v.push(control(2, maximized, &p, cx));
        v
    } else {
        Vec::new()
    };
    div().flex_shrink_0().child(
        div()
            .id("title-bar")
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(CAPTION_WIDTH))
            .pl(px(12.))
            .bg(p.base.hsla())
            .test_support()
            .on_mouse_down_out({
                let moving = moving.clone();
                move |_, _, cx| moving.update(cx, |m, _| *m = false)
            })
            .on_mouse_down(MouseButton::Left, drag(true))
            .on_mouse_up(MouseButton::Left, {
                let moving = moving.clone();
                move |_, _, cx| moving.update(cx, |m, _| *m = false)
            })
            .on_mouse_move({
                let moving = moving.clone();
                move |_, window, cx| {
                    if *moving.read(cx) {
                        moving.update(cx, |m, _| *m = false);
                        window.start_window_move();
                    }
                }
            })
            .child(
                div()
                    .id("bar")
                    .flex()
                    .h_full()
                    .justify_between()
                    .flex_shrink_0()
                    .flex_1()
                    .window_control_area(gpui_kit::WindowControlArea::Drag)
                    .when_fullscreen(window.is_fullscreen())
                    .child(content),
            )
            .child(div().id("window-controls").test_support().flex().items_center().flex_shrink_0().h_full().children(buttons)),
    )
    .into_any_element()
}

trait FullscreenPad: Styled + Sized {
    fn when_fullscreen(self, on: bool) -> Self {
        if on { self.pl(px(12.)) } else { self }
    }
}

impl<T: Styled> FullscreenPad for T {}

/// One of the 34 px caption buttons: named for assistive technology (with Invoke), and Windows' own hit-test area, so
/// Snap layouts and the system's press handling stay. Close lights red on the pointer.
fn control(index: usize, maximized: bool, p: &crate::theme::Palette, cx: &App) -> AnyElement {
    use gpui_kit::assets::IconName;
    use gpui_kit::{Hsla, WindowControlArea};
    let dark = Theme::get(cx).id.is_dark();
    let (hover_bg, active_bg, hover_fg) = if index == 2 {
        // Kit's danger colours, as they are in each theme family.
        if dark {
            (Hsla { h: 0., s: 0.906, l: 0.708, a: 1. }, Hsla { h: 0., s: 0.906, l: 0.5664, a: 1. }, Hsla { h: 0., s: 0.722, l: 0.506, a: 1. })
        } else {
            (Hsla { h: 0., s: 0.842, l: 0.602, a: 1. }, Hsla { h: 0., s: 0.842, l: 0.5418, a: 1. }, Hsla { h: 0., s: 0., l: 0.98, a: 1. })
        }
    } else {
        (p.hover.hsla(), p.hover.hsla(), p.fg.hsla())
    };
    let (icon, area, name) = match (index, maximized) {
        (0, _) => (IconName::WindowMinimize, WindowControlArea::Min, "Minimize"),
        (1, true) => (IconName::WindowRestore, WindowControlArea::Max, "Restore"),
        (1, false) => (IconName::WindowMaximize, WindowControlArea::Max, "Maximize"),
        _ => (IconName::WindowClose, WindowControlArea::Close, "Close"),
    };
    div()
        .id(SharedString::from(format!("caption-{}", name.to_lowercase())))
        .role(Role::Button)
        .aria_label(name)
        .test_support()
        .flex()
        .w(px(CAPTION_WIDTH))
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .items_center()
        .text_color(p.fg.hsla())
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .active(move |s| s.bg(active_bg).text_color(hover_fg))
        .window_control_area(area)
        // The pointer reaches these through Windows' hit test; assistive technology gets Invoke.
        .on_a11y_action(gpui_kit::AccessibleAction::Click, move |_, window, _| caption_action(index, window))
        .child(crate::icon::IconView::named(icon).sized(px(14.)))
        .into_any_element()
}

/// A row of ghost buttons under the title bar, with an optional divider between groups.
#[derive(IntoElement, Default)]
pub struct Toolbar {
    groups: Vec<Vec<AnyElement>>,
}

impl Toolbar {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn group(mut self, children: Vec<AnyElement>) -> Self {
        self.groups.push(children);
        self
    }
}

impl RenderOnce for Toolbar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        // A hairline between groups, quiet as the panes' own seams.
        let border = p.border.hsla();
        let mut row = div().flex().flex_none().items_center().h(px(38.)).px(px(8.)).gap(px(2.));
        for (i, group) in self.groups.into_iter().enumerate() {
            if i > 0 {
                row = row.child(div().w(px(1.)).h(px(18.)).mx(px(6.)).bg(border));
            }
            row = row.children(group);
        }
        row
    }
}

/// A raised content region with the pane rim (`Surface::Card`; with all four borders, `Radius::Md` and the pane sheen).
#[derive(IntoElement)]
pub struct Card {
    children: Vec<AnyElement>,
    grow: bool,
    width: Option<f32>,
    height: Option<f32>,
    pad: Option<Space>,
    holed: bool,
    flat: bool,
    borders: Borders,
}

/// Which edges of a [`Card`] draw its border.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Borders {
    /// All four, with the card's corners (the default).
    #[default]
    All,
    /// Top and bottom only: a pane beside another card whose border already draws the line between them (the
    /// Explorer beside the content card), so it isn't doubled.
    TopBottom,
    /// Left and right only.
    Sides,
    /// None: the surface alone.
    None,
}

impl Card {
    pub fn new() -> Self {
        Card { children: Vec::new(), grow: false, width: None, height: None, pad: None, holed: false, flat: false, borders: Borders::All }
    }
    /// A pane inside another card: no surface, border or corners of its own (the card around it has them), only the
    /// card's layout. A flat card that is `holed` leaves painting around the hole to the card around it.
    pub fn flat(mut self) -> Self {
        self.flat = true;
        self
    }
    /// Which edges draw the border (default all four). A flat card draws none whatever this says.
    pub fn borders(mut self, borders: Borders) -> Self {
        self.borders = borders;
        self
    }
    /// A card that holds a 3D viewport: its surface is painted around the viewport's hole, not under it
    /// ([`crate::holes::surface_around`]).
    pub fn holed(mut self) -> Self {
        self.holed = true;
        self
    }
    /// A height the app worked out (a pane the user sized, a 16:9 render).
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }
    pub fn width(mut self, width: crate::tokens::Width) -> Self {
        self.width = Some(width.px());
        self
    }
    /// A width the app worked out, in px (a pane fitted to the window).
    pub fn width_px(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    pub fn pad(mut self, pad: Space) -> Self {
        self.pad = Some(pad);
        self
    }
}

impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Card {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let mut d = div().relative().flex().flex_col().min_w_0().min_h_0().overflow_hidden();
        if !self.flat {
            // A framed pane is a plate on the chassis: the pane rim on every edge it draws, and with all four a
            // `Radius::Md` chamfer and the pane's sheen (none under a contrast theme, where the rim is the system's edge).
            let framed = self.borders == Borders::All;
            d = match self.borders {
                Borders::All => d.border_1().rounded(Radius::Md.px()),
                Borders::TopBottom => d.border_t_1().border_b_1(),
                Borders::Sides => d.border_l_1().border_r_1(),
                Borders::None => d,
            }
            .border_color(crate::elevation::pane_rim(cx));
            d = if self.holed {
                // The surface is painted around the viewport's hole, so there is nothing for a sheen to sit on.
                d.child(crate::holes::surface_around(crate::theme::Surface::Card, if framed { Radius::Md } else { Radius::Xl }))
            } else if framed {
                d.bg(p.card.hsla()).shadow(crate::elevation::pane_sheen(cx))
            } else {
                d.bg(p.card.hsla())
            };
        }
        if self.grow {
            d = d.flex_1();
        }
        if let Some(w) = self.width {
            d = d.flex_none().w(px(w));
        }
        if let Some(h) = self.height {
            d = d.flex_none().h(px(h));
        }
        if let Some(pad) = self.pad {
            d = d.p(pad.px()).gap(Space::S2_5.px());
        }
        d.children(self.children)
    }
}

/// Two panes stacked with a hairline drag handle; the split is remembered by base's resizable state.
///
/// GPUI Kit's handle can be grabbed 4 px either side of its line. The split adds `SPLIT_REACH` more on each side,
/// so the seam is easy to catch; a drag there moves the same split the handle does.
#[derive(IntoElement)]
pub struct VerticalSplit {
    id: ElementId,
    top: AnyElement,
    bottom: AnyElement,
    top_height: f32,
    restore: Option<f32>,
    range: (f32, f32),
    on_change: Option<SeamChange>,
    track: Option<SeamHandle>,
    weights: Option<(f32, f32)>,
    range_set: bool,
}

type SeamChange = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// Where a [`VerticalSplit`]'s seam is: `None` until it has been drawn.
pub type SeamHandle = Rc<std::cell::Cell<Option<f32>>>;

impl VerticalSplit {
    /// `top_height` is where the seam starts; after that the user's drags own it (read it with `on_change` or
    /// [`VerticalSplit::track`], put it back with [`VerticalSplit::seam`]).
    pub fn new(id: impl Into<ElementId>, top: impl IntoElement, bottom: impl IntoElement, top_height: f32) -> Self {
        VerticalSplit {
            id: id.into(),
            top: top.into_any_element(),
            bottom: bottom.into_any_element(),
            top_height,
            restore: None,
            range: (160., 900.),
            on_change: None,
            track: None,
            weights: None,
            range_set: false,
        }
    }
    /// The panes share the split's height in the ratio `top : bottom` (a `QSplitter` with those stretch factors: Radiant's Prefab Browser gives its tree
    /// 3 and its label 1). The split measures its own height: the seam starts at the top pane's share and follows the split when it grows or shrinks, the
    /// ratio being whatever the seam last was (a drag sets it). Until the first measure the seam is at `top_height` from [`VerticalSplit::new`]. Without
    /// [`VerticalSplit::range`] the top pane may take any height from 40 px up, not the default 160 to 900.
    pub fn weights(mut self, top: f32, bottom: f32) -> Self {
        self.weights = Some((top, bottom));
        self
    }
    /// Moves the seam to `height` (the top pane's height) when this differs from what was asked for last time: a
    /// restored layout, or a Reset. Between changes of this value the user's drags stand. The first call places the
    /// seam from the start, so `top_height` can be left as the default.
    pub fn seam(mut self, height: f32) -> Self {
        self.restore = Some(height);
        self
    }
    /// The least and most the top pane may be, in px (default 160 to 900).
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.range = (min, max);
        self.range_set = true;
        self
    }
    /// Called with the top pane's height each time the seam moves, by a drag or by [`VerticalSplit::seam`]: the app
    /// keeps it to save.
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
    /// Keeps `handle` at the top pane's height as it is drawn, for an app that reads the seam when it saves.
    pub fn track(mut self, handle: &SeamHandle) -> Self {
        self.track = Some(handle.clone());
        self
    }
}

/// The extra grab band on each side of the split's handle.
const SPLIT_REACH: f32 = 5.;
/// GPUI Kit's own band: its 1 px line with 4 px either side, starting 4 px above the seam.
const HANDLE_ABOVE: f32 = 4.;
const HANDLE_BAND: f32 = 9.;

/// A drag that started in one of the split's extra grab bands: the split's key, so each split answers only its own.
#[derive(Clone)]
struct SplitDrag(SharedString);

/// Dragging the split shows nothing under the pointer; the panes move instead.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// What a weighted split remembers between frames: the height it was last measured at (the seam was last placed for it) and the share of that height
/// the top pane has.
#[derive(Clone, Copy)]
struct WeightedSeam {
    height: f32,
    placed_for: f32,
    share: f32,
}

impl RenderOnce for VerticalSplit {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!("{:?}", self.id));
        let state = window.use_keyed_state(ElementId::from(SharedString::from(format!("{key}-split"))), cx, |_, _| ResizableState::default());
        // Where the pointer and the seam were when a band was pressed. GPUI starts the drag a few pixels later, so
        // the seam follows the pointer's movement from the press rather than from the drag's start.
        let pressed: Entity<(Pixels, Pixels)> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{key}-pressed"))), cx, |_, _| (px(0.), px(0.)));
        let seam = state.read(cx).sizes().first().copied().unwrap_or(px(self.top_height));
        if let Some(handle) = &self.track {
            handle.set(Some(f32::from(seam)));
        }
        // A value the app asked for that it did not ask for last time moves the seam there.
        let top_height = self.restore.unwrap_or(self.top_height);
        let asked: Entity<Option<f32>> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{key}-asked"))), cx, |_, _| None);
        if let Some(want) = self.restore
            && *asked.read(cx) != Some(want)
        {
            let first = asked.read(cx).is_none();
            asked.update(cx, |a, _| *a = Some(want));
            if !first {
                let (state, on_change) = (state.clone(), self.on_change.clone());
                window.defer(cx, move |window, cx| {
                    state.update(cx, |s, cx| s.resize_panel(0, px(want), window, cx));
                    if let Some(h) = &on_change {
                        let now = state.read(cx).sizes().first().map_or(want, |h| f32::from(*h));
                        h(now, window, cx);
                    }
                });
            }
        }
        let band = |id: &'static str, from_seam: f32| {
            let (state, pressed) = (state.clone(), pressed.clone());
            div()
                .id(id)
                .test_support()
                .absolute()
                .left_0()
                .right_0()
                .top(seam + px(from_seam))
                .h(px(SPLIT_REACH))
                .occlude()
                .cursor_row_resize()
                .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                    let seam = state.read(cx).sizes().first().copied().unwrap_or(seam);
                    pressed.update(cx, |p, _| *p = (e.position.y, seam));
                })
                .on_drag(SplitDrag(key.clone()), |_, _, _, cx| cx.new(|_| NoPreview))
        };
        let resize = {
            let (state, pressed, own, on_change) = (state.clone(), pressed.clone(), key.clone(), self.on_change.clone());
            move |e: &DragMoveEvent<SplitDrag>, window: &mut Window, cx: &mut App| {
                if e.drag(cx).0 != own {
                    return;
                }
                let (pointer, seam) = *pressed.read(cx);
                let top = seam + (e.event.position.y - pointer);
                state.update(cx, |s, cx| s.resize_panel(0, top, window, cx));
                if let Some(h) = &on_change {
                    let now = state.read(cx).sizes().first().map(|h| f32::from(*h));
                    if let Some(now) = now {
                        h(now, window, cx);
                    }
                }
            }
        };
        let kit_change = self.on_change.clone();
        // A weighted split: the seam follows the measured height by the remembered share (the share is where the seam is while the height holds still).
        let weighted: Option<Entity<WeightedSeam>> = self.weights.map(|(top, bottom)| {
            let share = if top + bottom > 0. { top / (top + bottom) } else { 0.5 };
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{key}-weighted"))), cx, move |_, _| WeightedSeam {
                height: 0.,
                placed_for: 0.,
                share,
            })
        });
        if let Some(w) = &weighted {
            let now = *w.read(cx);
            if now.height > 0. && (now.height - now.placed_for).abs() <= 0.5 {
                let at = (f32::from(seam) / now.height).clamp(0., 1.);
                w.update(cx, |w, _| w.share = at);
            } else if now.height > 0. {
                w.update(cx, |w, _| w.placed_for = w.height);
                let want = now.height * now.share;
                let (state, on_change) = (state.clone(), self.on_change.clone());
                window.defer(cx, move |window, cx| {
                    state.update(cx, |s, cx| s.resize_panel(0, px(want), window, cx));
                    if let Some(h) = &on_change {
                        let at = state.read(cx).sizes().first().map_or(want, |h| f32::from(*h));
                        h(at, window, cx);
                    }
                });
            }
        }
        let range = if self.weights.is_some() && !self.range_set { (40., 100_000.) } else { self.range };
        div()
            .id(self.id.clone())
            .relative()
            .size_full()
            .on_prepaint(move |bounds, _, cx| {
                if let Some(w) = &weighted {
                    let now = f32::from(bounds.size.height);
                    w.update(cx, |w, _| w.height = now);
                }
            })
            .on_drag_move(resize)
            .child(
                v_resizable(self.id)
                    .with_state(&state)
                    // The kit's own handle moves the seam too.
                    .on_resize(move |state, window, cx| {
                        if let Some(h) = &kit_change
                            && let Some(now) = state.read(cx).sizes().first().map(|h| f32::from(*h))
                        {
                            h(now, window, cx);
                        }
                    })
                    .child(resizable_panel().size(px(top_height)).size_range(px(range.0)..px(range.1)).child(self.top))
                    .child(resizable_panel().child(self.bottom)),
            )
            .child(band("split-reach-above", -HANDLE_ABOVE - SPLIT_REACH))
            .child(band("split-reach-below", HANDLE_BAND - HANDLE_ABOVE))
            // The seam itself, for screen readers and Chase: a splitter whose value is the top pane's height.
            .child(
                div()
                    .id("split-seam")
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(seam)
                    .h(px(1.))
                    .role(Role::Splitter)
                    .aria_label("Resize the panes")
                    .aria_value(format!("{:.0} px", f32::from(seam)))
                    .test_support(),
            )
    }
}

/// The 34 px status bar: progress line on top, live status on the left, last result on the right.
#[derive(IntoElement)]
pub struct StatusBar {
    progress: Option<Option<f32>>,
    left: Vec<AnyElement>,
    message: Option<SharedString>,
    right: Option<SharedString>,
    right_tooltip: Option<SharedString>,
    wrap: Option<usize>,
    fields: Vec<StatusField>,
}

/// One of the status bar's trailing fields: its own element with a stable id, so each can be told apart, read and
/// pointed at on its own (Chase reads `value`; a screen reader reads `label` and `value`).
///
/// # Use when
/// A reading that changes by itself (a camera position, a grid size, a selection count) and that a test or a
/// screen reader should find by name.
/// # Don't use when
/// One line of status: use `StatusBar::message`.
#[derive(Clone)]
pub struct StatusField {
    id: SharedString,
    label: SharedString,
    value: SharedString,
    tooltip: Option<SharedString>,
    min_width: Option<f32>,
}

impl StatusField {
    /// `id` is the element's stable id (`status-field-<id>`); `label` names the field ("Camera position"); `value`
    /// is what it shows.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        StatusField { id: id.into(), label: label.into(), value: value.into(), tooltip: None, min_width: None }
    }
    /// What the field means, on hover.
    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }
    /// Keeps the field at least this wide in px, so a reading that changes length does not shift its neighbours.
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = Some(width);
        self
    }
}

impl StatusBar {
    pub fn new() -> Self {
        StatusBar { progress: None, left: Vec::new(), message: None, right: None, right_tooltip: None, wrap: None, fields: Vec::new() }
    }
    /// A trailing field after the right-hand text, in order. Each is its own observable element.
    pub fn field(mut self, field: StatusField) -> Self {
        self.fields.push(field);
        self
    }
    /// The status line is small (12 px) and faint, and wraps to `lines` lines before ending in an ellipsis; the bar
    /// grows to fit them. Without this it is one 14 px line in a 32 px bar.
    pub fn wrap_message(mut self, lines: usize) -> Self {
        self.wrap = Some(lines);
        self
    }
    /// What the right-hand text means, on hover ("Mock data").
    pub fn right_tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.right_tooltip = Some(tip.into());
        self
    }
    /// `Some(None)` = indeterminate, `Some(Some(f))` = determinate, `None` = idle (the line's space is kept).
    pub fn progress(mut self, progress: Option<Option<f32>>) -> Self {
        self.progress = progress;
        self
    }
    pub fn left(mut self, child: impl IntoElement) -> Self {
        self.left.push(child.into_any_element());
        self
    }
    /// The live status line ("Ready", "Building · 0:12"), after any `left` items. It's the bar's accessible value,
    /// so screen readers and Chase read it.
    pub fn message(mut self, text: impl Into<SharedString>) -> Self {
        self.message = Some(text.into());
        self
    }
    pub fn right(mut self, text: impl Into<SharedString>) -> Self {
        self.right = Some(text.into());
        self
    }
}

impl Default for StatusBar {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for StatusBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let line = match self.progress {
            Some(fraction) => ProgressLine::new(fraction).into_any_element(),
            None => div().h(px(2.)).into_any_element(),
        };
        let message = self.message.clone();
        div()
            .id("status-bar")
            .role(Role::Status)
            .aria_label("Status")
            .aria_value(self.message.unwrap_or_default())
            .test_support()
            .flex()
            .flex_col()
            .flex_none()
            .border_t_1()
            .border_color(crate::elevation::pane_rim(cx))
            .child(line)
            .child({
                let wrap = self.wrap;
                let tip = self.right_tooltip;
                let row = div().flex().items_center().px(px(12.)).gap(px(10.));
                let row = if wrap.is_some() { row.min_h(px(32.)).py(px(4.)) } else { row.h(px(32.)) };
                let message = message.map(|m| match wrap {
                    Some(lines) => div()
                        .flex_1()
                        .min_w_0()
                        .line_clamp(lines)
                        .text_ellipsis()
                        .child(crate::primitives::text(crate::tokens::Text::Caption, m).fg(crate::theme::Fg::Subtle))
                        .into_any_element(),
                    None => crate::primitives::text(crate::tokens::Text::Body, m).fg(crate::theme::Fg::Muted).into_any_element(),
                });
                let right = self.right.map(|r| {
                    let el = div().id("status-right").flex_none().text_color(p.muted.hsla()).child(r);
                    match tip {
                        Some(tip) => el
                            .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
                            .into_any_element(),
                        None => el.into_any_element(),
                    }
                });
                let muted = p.muted.hsla();
                let fields = self.fields.into_iter().map(|f| {
                    let mut el = div()
                        .id(ElementId::from(SharedString::from(format!("status-field-{}", f.id))))
                        .role(Role::Status)
                        .aria_label(f.label)
                        .aria_value(f.value.clone())
                        .test_support()
                        .flex_none()
                        .text_color(muted)
                        .child(f.value);
                    if let Some(w) = f.min_width {
                        el = el.min_w(px(w));
                    }
                    match f.tooltip {
                        Some(tip) => el
                            .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
                            .into_any_element(),
                        None => el.into_any_element(),
                    }
                });
                row.children(self.left)
                    .children(message)
                    .children(wrap.is_none().then(|| div().flex_1()))
                    .children(right)
                    .children(fields)
            })
    }
}

/// The sidebar's foot (Apex 0.4.4): a problems link, a note ("Mock data"), and the status line: 12 px, faint, two
/// lines then an ellipsis. The status line is the foot's accessible value (role status), so screen readers and Chase
/// read it.
///
/// # Use when
/// A side pane has a line of news and a count or two to keep in view.
/// # Don't use when
/// The whole window needs a bar: use `StatusBar`.
#[derive(IntoElement)]
pub struct SidebarFoot {
    left: Vec<AnyElement>,
    note: Option<(SharedString, Option<SharedString>)>,
    message: SharedString,
}

impl SidebarFoot {
    pub fn new(message: impl Into<SharedString>) -> Self {
        SidebarFoot { left: Vec::new(), note: None, message: message.into() }
    }
    /// An item above the note and the line (a link).
    pub fn item(mut self, child: impl IntoElement) -> Self {
        self.left.push(child.into_any_element());
        self
    }
    /// A faint line of its own, with what it means on hover ("Mock data").
    pub fn note(mut self, text: impl Into<SharedString>, tip: impl Into<SharedString>) -> Self {
        self.note = Some((text.into(), Some(tip.into())));
        self
    }
}

impl RenderOnce for SidebarFoot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let note = self.note.map(|(text, tip)| {
            let el = div().id("foot-note").child(crate::primitives::text(crate::tokens::Text::Caption, text).fg(crate::theme::Fg::Subtle));
            match tip {
                Some(tip) => el.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx)).into_any_element(),
                None => el.into_any_element(),
            }
        });
        div()
            .id("sidebar-foot")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.))
            .pl(px(14.))
            .pr(px(10.))
            .pt(px(6.))
            .pb(px(10.))
            .children(self.left)
            .children(note)
            .child(
                div()
                    .id("status-bar")
                    .role(Role::Status)
                    .aria_label("Status")
                    .aria_value(self.message.clone())
                    .test_support()
                    .min_w_0()
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(crate::primitives::text(crate::tokens::Text::Caption, self.message).fg(crate::theme::Fg::Subtle)),
            )
    }
}

// ── Floating pieces: banners that wait while read, and a light-dismiss popup ────────────────────────────────────

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::deferred;

type HoldHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Tells its owner when the pointer or the keyboard is on its content, and when both have left. Used by a notice that
/// goes by itself: it waits while it is being read.
#[derive(IntoElement)]
pub struct HoldRegion {
    id: ElementId,
    child: AnyElement,
    on_hold: Option<HoldHandler>,
}

impl HoldRegion {
    pub fn new(id: impl Into<ElementId>, child: impl IntoElement) -> Self {
        HoldRegion { id: id.into(), child: child.into_any_element(), on_hold: None }
    }
    /// Runs with true when the pointer or keyboard focus arrives, false when neither is left.
    pub fn on_hold(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hold = Some(Rc::new(handler));
        self
    }
}

/// (pointer on it, keyboard in it, what the owner was last told).
type Held = Rc<Cell<(bool, bool, bool)>>;

impl RenderOnce for HoldRegion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held: Held = window.use_keyed_state((self.id.clone(), "held"), cx, |_, _| Rc::new(Cell::new((false, false, false)))).read(cx).clone();
        let focus = window.use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone().tab_stop(false);
        let handler = self.on_hold.clone();
        // Focus moves are seen when the region draws: a focus change redraws the window.
        let (pointer, _, told) = held.get();
        let keyboard = focus.contains_focused(window, cx);
        let now = pointer || keyboard;
        held.set((pointer, keyboard, told));
        if now != told {
            held.set((pointer, keyboard, now));
            if let Some(handler) = handler.clone() {
                window.defer(cx, move |window, cx| handler(now, window, cx));
            }
        }
        let hover = held.clone();
        div()
            .id(self.id)
            .track_focus(&focus)
            .on_hover(move |hovered, window, cx| {
                let (_, keyboard, told) = hover.get();
                let now = *hovered || keyboard;
                hover.set((*hovered, keyboard, now));
                if now != told
                    && let Some(handler) = &handler
                {
                    handler(now, window, cx);
                }
            })
            .child(self.child)
    }
}

/// A column of content with banners floating over its foot (centred, at most `max_width` wide, `margin` in from the
/// edges and the bottom) and an optional transient status toast at the bottom-right corner. Over the content, never in
/// a row of its own that would shove the panes under the pointer. A banner takes the pointer over its own surface (its
/// words, padding and edge), so a press, hover or wheel turn there never reaches the content under it. The strip beside
/// and between the banners passes everything through (T-040).
#[derive(IntoElement)]
pub struct BannerHost {
    content: AnyElement,
    banners: Vec<AnyElement>,
    toast: Option<SharedString>,
    max_width: f32,
    margin: f32,
}

impl BannerHost {
    pub fn new(content: impl IntoElement) -> Self {
        BannerHost { content: content.into_any_element(), banners: Vec::new(), toast: None, max_width: 760., margin: 16. }
    }
    /// The banners, newest first, each on the floating plane: a solid surface with a rim and a shadow.
    pub fn banners(mut self, banners: impl IntoIterator<Item = AnyElement>) -> Self {
        self.banners = banners.into_iter().collect();
        self
    }
    /// A transient status pill floating at the bottom-right corner; `None` or empty draws nothing.
    pub fn toast(mut self, message: Option<SharedString>) -> Self {
        self.toast = message.filter(|m| !m.is_empty());
        self
    }
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }
    pub fn margin(mut self, margin: f32) -> Self {
        self.margin = margin;
        self
    }
}

impl RenderOnce for BannerHost {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::elevation::{Elevate as _, Elevation};
        let mut host = div().relative().flex().flex_col().flex_1().min_w_0().min_h_0().child(self.content);
        let has_banners = !self.banners.is_empty();
        if has_banners {
            // Each banner floats: a solid overlay under its own tint and the floating plane's shadow. The banner's own
            // edge, in its intent, is the rim. A fill makes no hitbox in GPUI, so the surface occludes. Otherwise a
            // press on the words reached the pane underneath, and so did a press on the banner's own buttons. Its
            // controls are its children, hit first, so they still take their clicks. The gaps and the strip stay open.
            let (fill, shadow) = (Theme::get(cx).palette.overlay.hsla(), crate::elevation::shadows(Elevation::Popover, cx));
            let stack = div().flex().flex_col().gap(px(6.)).w_full().max_w(px(self.max_width)).children(
                self.banners.into_iter().map(|b| div().bg(fill).rounded(Radius::Sm.px()).shadow(shadow.clone()).occlude().child(b)),
            );
            host = host.child(
                div().absolute().bottom(px(self.margin)).left(px(self.margin)).right(px(self.margin)).flex().justify_center().child(stack),
            );
        }
        if let Some(msg) = self.toast {
            let bottom = if has_banners { self.margin + 52. } else { self.margin };
            let pill = div()
                .id("status-bar")
                .role(Role::Status)
                .aria_label("Status")
                .aria_value(msg.clone())
                .test_support()
                .absolute()
                .bottom(px(bottom))
                .right(px(self.margin))
                .max_w(px(420.))
                .px(px(10.))
                .py(px(5.))
                .elevated(Elevation::Popover, cx)
                .child(crate::primitives::text(crate::tokens::Text::Caption, msg).fg(crate::theme::Fg::Default).truncate());
            host = host.child(pill);
        }
        host
    }
}

/// A card under a corner of the window that closes when anything outside it is clicked: What's new, under the mark.
#[derive(IntoElement)]
pub struct Popup {
    id: ElementId,
    child: AnyElement,
    at: (f32, f32),
    width: f32,
    label: Option<SharedString>,
    on_dismiss: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl Popup {
    /// `at` is the card's top-left corner in the window.
    pub fn new(id: impl Into<ElementId>, at: (f32, f32), width: f32, child: impl IntoElement) -> Self {
        Popup { id: id.into(), child: child.into_any_element(), at, width, label: None, on_dismiss: None }
    }
    /// The card's accessible name (a group Chase finds as `role:group "<label>"`).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Popup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::elevation::{Elevate as _, Elevation};
        let dismiss = self.on_dismiss;
        let (left, right) = (dismiss.clone(), dismiss);
        let named = div()
            .id((self.id.clone(), "card"))
            .role(Role::Group)
            .aria_label(self.label.unwrap_or_default())
            .test_support();
        let card = named
            .absolute()
            .left(px(self.at.0))
            .top(px(self.at.1))
            .w(px(self.width))
            .p(px(14.))
            // A popover on the floating plane: rounded, rimmed and lifted off the panes under it.
            .elevated(Elevation::Popover, cx)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(self.child);
        deferred(
            div()
                .id(self.id)
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    if let Some(d) = &left {
                        d(window, cx);
                    }
                })
                .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                    if let Some(d) = &right {
                        d(window, cx);
                    }
                })
                .child(card),
        )
        .with_priority(10)
    }
}
