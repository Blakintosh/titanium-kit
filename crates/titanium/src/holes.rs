//! Windows that show a native layer through the UI: a 3D viewport composited *under* GPUI (the `viewport` crate),
//! seen through a hole the UI leaves for it.
//!
//! GPUI paints the whole window. For a hole to stay a hole, three things must hold, and this module owns all three
//! so an app can't get one wrong:
//!
//! 1. The window clears to transparent ([`hole_window_options`]).
//! 2. The kit's root doesn't paint the theme background over everything ([`open_hole_window`] sets the root's own
//!    background to transparent, for that window only).
//! 3. Something paints the base surface everywhere *except* the holes: [`open_hole_window`] wraps the app's view in
//!    a root whose backdrop paints [`Surface::Base`] around every hole punched this frame.
//!
//! An element that wants a hole calls [`punch`] during prepaint with its (clipped) bounds and a key. The backdrop,
//! painted first in the same frame, then knows every hole of the frame: it paints around them, then tells the
//! window's frame listeners ([`on_frame`]) which holes this frame has, so a native layer whose hole wasn't punched
//! (scrolled away, its tab hidden) can be parked.
//!
//! Panes that contain a hole must not paint their own background behind it; the backdrop already paints the base
//! surface, and anything opaque drawn over a hole (menus, dialogs, chips) still composites over the native layer.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, Global, Hsla, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, Task, Window, WindowId, WindowOptions, canvas, div,
    fill, point, px, size,
};

use crate::shell::WindowPlacement;
use crate::theme::{Surface, Theme};

/// One hole punched in a frame: the caller's key and the bounds it shows through, in the window's logical pixels,
/// already clipped to the punching element's content mask.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    pub key: u64,
    pub bounds: Bounds<Pixels>,
}

/// What a frame listener is told after each frame's backdrop is painted.
#[derive(Clone, Debug)]
pub struct HoleFrame {
    /// Every hole punched this frame, in punch order.
    pub holes: Vec<Hole>,
    /// The window's content size, logical pixels.
    pub window_size: gpui_kit::Size<Pixels>,
    pub scale: f32,
    /// The colour painted around the holes (the theme's base surface), for a native backstop that matches it.
    pub base: Hsla,
}

type Listener = Rc<dyn Fn(&HoleFrame, &mut Window, &mut App)>;

#[derive(Default)]
struct WindowHoles {
    current: Vec<Hole>,
    /// The holes of the frame being painted (set by the backdrop, which paints first).
    painted: Vec<Hole>,
    listeners: Vec<(u64, Listener)>,
}

#[derive(Default)]
struct HoleRegistry {
    windows: HashMap<WindowId, WindowHoles>,
    next_listener: u64,
}

impl Global for HoleRegistry {}

fn registry(cx: &mut App) -> &mut HoleRegistry {
    cx.default_global::<HoleRegistry>()
}

/// Window options for a window that hosts holes: Titanium's usual options with a transparent window background.
/// Open it with [`open_hole_window`]. Mica isn't offered: the backdrop paints an opaque base surface anyway.
pub fn hole_window_options(placement: Option<WindowPlacement>, cx: &App) -> WindowOptions {
    hole_window_options_sized(placement, crate::shell::MIN_WINDOW, None, cx)
}

/// [`hole_window_options`] with the app's own smallest size and first-run size ([`crate::shell::window_options_sized`]).
pub fn hole_window_options_sized(
    placement: Option<WindowPlacement>,
    min: (f32, f32),
    first_run: Option<(f32, f32)>,
    cx: &App,
) -> WindowOptions {
    let mut options = crate::shell::window_options_sized(false, placement, min, first_run, cx);
    options.window_background = gpui_kit::WindowBackgroundAppearance::Transparent;
    options
}

/// Options for a secondary window that hosts holes (a preview popped out): Titanium's title bar, a transparent
/// background, `min` as its smallest size, and `placement` restored only where the point `grab` in from its top-left
/// lands on a display's work area; otherwise `default` centred on the main display. Only a windowed placement is
/// sized; a maximized one opens maximized there.
pub fn hole_tool_window_options(
    placement: Option<WindowPlacement>,
    default: (f32, f32),
    min: (f32, f32),
    grab: (f32, f32),
    cx: &App,
) -> WindowOptions {
    let mut options = crate::shell::base_window_options();
    options.window_background = gpui_kit::WindowBackgroundAppearance::Transparent;
    options.window_min_size = Some(size(px(min.0), px(min.1)));
    let displays: Vec<Bounds<Pixels>> = cx.displays().iter().map(|d| d.visible_bounds()).collect();
    #[allow(clippy::cast_possible_truncation)]
    let restored = placement.filter(|p| p.width.is_finite() && p.height.is_finite()).and_then(|p| {
        let (x, y) = (p.x as f32, p.y as f32);
        let at = point(px(x + grab.0), px(y + grab.1));
        displays.iter().any(|d| d.contains(&at)).then(|| {
            let bounds = Bounds { origin: point(px(x), px(y)), size: size(px((p.width as f32).max(min.0)), px((p.height as f32).max(min.1))) };
            if p.maximized { gpui_kit::WindowBounds::Maximized(bounds) } else { gpui_kit::WindowBounds::Windowed(bounds) }
        })
    });
    options.window_bounds = restored.or_else(|| {
        Some(gpui_kit::WindowBounds::Windowed(Bounds::centered(None, size(px(default.0), px(default.1)), cx)))
    });
    options
}

/// Opens a window that can show native layers through holes (see the module docs). `options` should come from
/// [`hole_window_options`]. Resolves to the window and the app's view once the window is open, as
/// `gpui_kit::open_window` does; dropping the task before then cancels the window.
pub fn open_hole_window<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<V>)>> {
    let built = Rc::new(RefCell::new(None));
    let opened = gpui_kit::open_window(options, cx, {
        let built = built.clone();
        move |window, cx| {
            let view = build(window, cx);
            *built.borrow_mut() = Some(view.clone());
            cx.new(|_| HoleRoot { view: view.into() })
        }
    });
    cx.spawn(async move |cx| {
        let (handle, _root) = opened.await?;
        handle.update(cx, |_, window, cx| {
            // The kit root paints the theme background over the whole window; this window's root paints nothing, and
            // the backdrop below paints the base surface around the holes instead.
            gpui_kit::base::Root::update(window, cx, |root, _, cx| {
                gpui_kit::Styled::style(root).background = Some(gpui_kit::transparent_black().into());
                cx.notify();
            });
        })?;
        let view = built.borrow_mut().take().ok_or_else(|| anyhow::anyhow!("open_hole_window: the build closure didn't run"))?;
        Ok((handle, view))
    })
}

/// The root of a hole window: the backdrop, then the app's view over it.
struct HoleRoot {
    view: gpui_kit::AnyView,
}

impl Render for HoleRoot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(backdrop())
            .child(div().absolute().inset_0().child(self.view.clone()))
    }
}

/// The base surface everywhere but this frame's holes. Painted before the app's view, after every element's
/// prepaint, so it sees all of the frame's holes.
fn backdrop() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, (), window, cx| {
            let base = Theme::get(cx).surface_color(Surface::Base).hsla();
            let id = window.window_handle().window_id();
            let holes = {
                let w = registry(cx).windows.entry(id).or_default();
                w.painted = std::mem::take(&mut w.current);
                w.painted.clone()
            };
            for rect in around(bounds, holes.iter().map(|h| h.bounds)) {
                window.paint_quad(fill(rect, base));
            }
            let listeners: Vec<Listener> = registry(cx)
                .windows
                .get(&id)
                .map(|w| w.listeners.iter().map(|(_, l)| l.clone()).collect())
                .unwrap_or_default();
            if listeners.is_empty() {
                return;
            }
            let frame = HoleFrame {
                holes,
                window_size: window.viewport_size(),
                scale: window.scale_factor(),
                base,
            };
            for l in listeners {
                l(&frame, window, cx);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Leaves a hole at `bounds` (logical pixels, clipped to the current content mask) in this frame. Call during
/// prepaint, every frame the hole should be there; a hole not punched in a frame is gone in that frame.
pub fn punch(
    window: &mut Window,
    cx: &mut App,
    key: u64,
    bounds: Bounds<Pixels>,
) -> Option<Bounds<Pixels>> {
    let clipped = bounds.intersect(&window.content_mask().bounds);
    if clipped.size.width <= px(0.) || clipped.size.height <= px(0.) {
        return None;
    }
    let id = window.window_handle().window_id();
    let current = &mut registry(cx).windows.entry(id).or_default().current;
    match current.iter_mut().find(|h| h.key == key) {
        Some(h) => h.bounds = clipped,
        None => current.push(Hole {
            key,
            bounds: clipped,
        }),
    }
    Some(clipped)
}

/// Paints `surface` over the element's bounds except where this frame's holes are, with `radius` corners where a
/// corner is painted at all. For a pane that holds a viewport (a [`crate::shell::Card`] made `holed`): put it first,
/// absolutely filling the pane.
pub fn surface_around(surface: Surface, radius: crate::tokens::Radius) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let color = Theme::get(cx).surface_color(surface).hsla();
            let id = window.window_handle().window_id();
            let holes: Vec<Bounds<Pixels>> =
                registry(cx).windows.get(&id).map(|w| w.painted.iter().map(|h| h.bounds).collect()).unwrap_or_default();
            let r = radius.px();
            for rect in around(bounds, holes) {
                let corners = gpui_kit::Corners {
                    top_left: if rect.left() <= bounds.left() && rect.top() <= bounds.top() { r } else { px(0.) },
                    top_right: if rect.right() >= bounds.right() && rect.top() <= bounds.top() { r } else { px(0.) },
                    bottom_left: if rect.left() <= bounds.left() && rect.bottom() >= bounds.bottom() { r } else { px(0.) },
                    bottom_right: if rect.right() >= bounds.right() && rect.bottom() >= bounds.bottom() { r } else { px(0.) },
                };
                window.paint_quad(fill(rect, color).corner_radii(corners));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Calls `f` after every frame of `window` with that frame's holes. Returns a key for [`remove_listener`].
pub fn on_frame(
    window: &Window,
    cx: &mut App,
    f: impl Fn(&HoleFrame, &mut Window, &mut App) + 'static,
) -> u64 {
    let id = window.window_handle().window_id();
    let reg = registry(cx);
    reg.next_listener += 1;
    let key = reg.next_listener;
    reg.windows
        .entry(id)
        .or_default()
        .listeners
        .push((key, Rc::new(f)));
    key
}

/// Stops a listener added by [`on_frame`].
pub fn remove_listener(window: &Window, cx: &mut App, key: u64) {
    let id = window.window_handle().window_id();
    if let Some(w) = registry(cx).windows.get_mut(&id) {
        w.listeners.retain(|(k, _)| *k != key);
    }
}

/// The parts of `area` outside every hole, as row bands: the area is cut at every hole edge into a grid, and each
/// row's uncovered cells are merged into runs.
pub fn around(
    area: Bounds<Pixels>,
    holes: impl IntoIterator<Item = Bounds<Pixels>>,
) -> Vec<Bounds<Pixels>> {
    let holes: Vec<Bounds<Pixels>> = holes
        .into_iter()
        .map(|h| h.intersect(&area))
        .filter(|h| h.size.width > px(0.) && h.size.height > px(0.))
        .collect();
    if holes.is_empty() {
        return vec![area];
    }
    let (left, top, right, bottom) = (area.left(), area.top(), area.right(), area.bottom());
    let mut xs = vec![left, right];
    let mut ys = vec![top, bottom];
    for h in &holes {
        xs.extend([h.left(), h.right()]);
        ys.extend([h.top(), h.bottom()]);
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    xs.dedup();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    ys.dedup();
    let mut out = Vec::new();
    for row in ys.windows(2) {
        let (y0, y1) = (row[0], row[1]);
        if y1 <= y0 {
            continue;
        }
        let mut run: Option<Pixels> = None;
        for col in xs.windows(2) {
            let (x0, x1) = (col[0], col[1]);
            if x1 <= x0 {
                continue;
            }
            let (cx_, cy) = ((x0 + x1) / 2., (y0 + y1) / 2.);
            let covered = holes
                .iter()
                .any(|h| cx_ > h.left() && cx_ < h.right() && cy > h.top() && cy < h.bottom());
            match (covered, run) {
                (false, None) => run = Some(x0),
                (true, Some(start)) => {
                    out.push(Bounds {
                        origin: point(start, y0),
                        size: size(x0 - start, y1 - y0),
                    });
                    run = None;
                }
                _ => {}
            }
        }
        if let Some(start) = run {
            out.push(Bounds {
                origin: point(start, y0),
                size: size(right - start, y1 - y0),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w), px(h)),
        }
    }

    fn area(rects: &[Bounds<Pixels>]) -> f32 {
        rects
            .iter()
            .map(|r| f32::from(r.size.width) * f32::from(r.size.height))
            .sum()
    }

    #[test]
    fn no_hole_is_the_whole_area() {
        assert_eq!(around(b(0., 0., 10., 10.), []), vec![b(0., 0., 10., 10.)]);
    }

    #[test]
    fn the_rects_around_holes_cover_everything_else_exactly() {
        let whole = b(0., 0., 100., 80.);
        let holes = [
            b(10., 10., 30., 20.),
            b(50., 5., 40., 60.),
            b(20., 25., 40., 30.),
        ];
        let rects = around(whole, holes);
        // No rect overlaps a hole, and the painted area is the whole minus the holes' union.
        for r in &rects {
            for h in holes {
                let i = r.intersect(&h);
                assert!(
                    i.size.width <= px(0.) || i.size.height <= px(0.),
                    "{r:?} overlaps {h:?}"
                );
            }
        }
        // Union of holes by sampling a grid of points.
        let mut covered = 0.0;
        for y in 0..80 {
            for x in 0..100 {
                let (px_, py) = (x as f32 + 0.5, y as f32 + 0.5);
                if holes.iter().any(|h| {
                    px_ > f32::from(h.left())
                        && px_ < f32::from(h.right())
                        && py > f32::from(h.top())
                        && py < f32::from(h.bottom())
                }) {
                    covered += 1.0;
                }
            }
        }
        assert!((area(&rects) - (8000.0 - covered)).abs() < 0.01);
    }

    #[test]
    fn a_hole_outside_the_area_changes_nothing() {
        assert_eq!(
            around(b(0., 0., 10., 10.), [b(20., 20., 5., 5.)]),
            vec![b(0., 0., 10., 10.)]
        );
    }
}
