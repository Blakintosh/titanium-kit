//! Sideways scrolling for content that is wider than its pane while something beside it stays put: a grid's columns
//! scroll under a fixed first column, a record table's cells under its row numbers and buttons. One [`HScroll`] is
//! shared by every row and the header, so they move together; [`HScrollBar`] is its bar.
//!
//! Shift+wheel or a sideways wheel scrolls it (50 px a notch); a plain wheel is left to the vertical scroller.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    App, Bounds, DispatchPhase, Hitbox, HitboxBehavior, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, RenderOnce, Role, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, canvas, div, fill, point, px, size,
};

use crate::theme::Theme;

/// How far one wheel notch scrolls sideways.
pub const NOTCH: f32 = 50.;
/// The thumb is never shorter than this.
pub const MIN_THUMB: f32 = 24.;
/// The bar's height.
pub const BAR: f32 = 12.;

#[derive(Default)]
struct Inner {
    offset: Cell<f32>,
    viewport: Cell<f32>,
    content: Cell<f32>,
    /// A thumb drag: where it was pressed and the offset then.
    drag: Cell<Option<(f32, f32)>>,
    /// The pointer is over the bar (its thumb firms up).
    hover: Cell<bool>,
}

/// Where sideways content is scrolled to, and how wide its pane and content were when last drawn. Cheap to clone:
/// clones share the position.
#[derive(Clone, Default)]
pub struct HScroll(Rc<Inner>);

impl std::fmt::Debug for HScroll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HScroll").field("offset", &self.offset()).finish()
    }
}

impl HScroll {
    pub fn new() -> Self {
        HScroll::default()
    }

    /// How far the content is scrolled left, in px.
    pub fn offset(&self) -> f32 {
        self.0.offset.get()
    }

    /// How wide the pane was when last drawn (0 before it has been).
    pub fn viewport(&self) -> f32 {
        self.0.viewport.get()
    }

    /// The most it can scroll.
    pub fn max_offset(&self) -> f32 {
        (self.0.content.get() - self.0.viewport.get()).max(0.)
    }

    /// Whether the content is wider than its pane.
    pub fn can_scroll(&self) -> bool {
        self.max_offset() > 0.5
    }

    /// Scrolls to `x` (clamped). Returns whether it moved.
    pub fn set_offset(&self, x: f32) -> bool {
        let x = x.clamp(0., self.max_offset());
        let moved = (x - self.offset()).abs() > 0.01;
        self.0.offset.set(x);
        moved
    }

    pub fn scroll_by(&self, dx: f32) -> bool {
        self.set_offset(self.offset() + dx)
    }

    /// Back to the start (a new table opens at its first column).
    pub fn reset(&self) {
        self.0.offset.set(0.);
    }

    /// Scrolls just enough to show `left..left + width` (a cell the keyboard went to).
    pub fn reveal(&self, left: f32, width: f32) -> bool {
        let (offset, viewport) = (self.offset(), self.0.viewport.get());
        if viewport <= 0. {
            return false;
        }
        if left < offset {
            self.set_offset(left)
        } else if left + width > offset + viewport {
            self.set_offset(left + width - viewport)
        } else {
            false
        }
    }

    /// The pane is `viewport` wide and the content `content`: the offset is kept within them. Returns whether either
    /// changed (the caller redraws, so what is built follows). For content the app lays out itself (a painted track),
    /// which no `HScroll` region measures.
    pub fn set_extent(&self, viewport: f32, content: f32) -> bool {
        let changed = (viewport - self.0.viewport.get()).abs() > 0.5 || (content - self.0.content.get()).abs() > 0.5;
        self.0.viewport.set(viewport);
        self.0.content.set(content);
        let clamped = self.offset().clamp(0., self.max_offset());
        self.0.offset.set(clamped);
        changed
    }

    /// The columns (of `widths`) worth building now: those in the pane plus `buffer` px either side. Returns them and
    /// the widths of the columns left out before and after them.
    pub fn visible(&self, widths: &[f32], buffer: f32) -> (Range<usize>, f32, f32) {
        visible_columns(widths, self.offset(), self.0.viewport.get(), buffer)
    }

    /// A wheel event's sideways move, when it is one (Shift+wheel, or a sideways wheel).
    fn wheel_dx(event: &ScrollEvent) -> Option<f32> {
        let d = match event.delta {
            ScrollDelta::Pixels(p) => point(f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(l) => point(l.x * NOTCH, l.y * NOTCH),
        };
        let dx = if event.modifiers.shift && d.x.abs() < 0.01 { d.y } else { d.x };
        (dx.abs() > 0.01).then_some(-dx)
    }
}

/// The columns of `widths` that overlap `offset - buffer .. offset + viewport + buffer`, and the widths before and
/// after them. Before the pane is measured (`viewport` 0) the first columns that fill 1,200 px are taken.
pub fn visible_columns(widths: &[f32], offset: f32, viewport: f32, buffer: f32) -> (Range<usize>, f32, f32) {
    let viewport = if viewport <= 0. { 1200. } else { viewport };
    let (from, to) = (offset - buffer, offset + viewport + buffer);
    let mut x = 0.;
    let (mut start, mut end) = (widths.len(), widths.len());
    let mut before = 0.;
    for (i, w) in widths.iter().enumerate() {
        let right = x + w;
        if start == widths.len() && right > from {
            start = i;
            before = x;
        }
        if x >= to {
            end = i;
            break;
        }
        x = right;
    }
    if start > end {
        start = end;
    }
    let total: f32 = widths.iter().sum();
    let shown: f32 = widths[start..end].iter().sum();
    (start..end, before, (total - before - shown).max(0.))
}

/// Listens for Shift+wheel and sideways wheel over `bounds` before anything inside sees it, and scrolls `scroll`.
/// Put it in the region's paint (as a canvas child).
pub(crate) fn wheel_catcher(scroll: HScroll) -> impl IntoElement {
    canvas(
        |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_: Bounds<Pixels>, region: Hitbox, window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                // Not under a dialog or a menu.
                if phase != DispatchPhase::Capture || !region.should_handle_scroll(window) || !scroll.can_scroll() {
                    return;
                }
                if let Some(dx) = HScroll::wheel_dx(event) {
                    cx.stop_propagation();
                    if scroll.scroll_by(dx) {
                        window.refresh();
                    }
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// Tells `scroll` how wide its pane is each time the pane is laid out; a change redraws the window next frame.
pub(crate) fn measure(scroll: HScroll, content: f32) -> impl IntoElement {
    canvas(
        move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            if scroll.set_extent(f32::from(bounds.size.width), content) {
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// What the bar calls with the new offset when it moves the content.
type ScrollHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// The sideways scroll bar of an [`HScroll`]: a thin track with a thumb to drag; a press on the track pages. It shows
/// only while there is something to scroll, and keeps its height either way so nothing moves.
///
/// # Use when
/// Under (or beside) content that scrolls sideways with an [`HScroll`].
/// # Don't use when
/// The content scrolls vertically: lists bring their own bar.
/// # Example
/// ```ignore
/// HScrollBar::new("kick-scroll", &self.scroll)
/// ```
#[derive(IntoElement)]
pub struct HScrollBar {
    id: SharedString,
    scroll: HScroll,
    on_scroll: Option<ScrollHandler>,
}

impl HScrollBar {
    pub fn new(id: impl Into<SharedString>, scroll: &HScroll) -> Self {
        HScrollBar { id: id.into(), scroll: scroll.clone(), on_scroll: None }
    }
    /// Called with the new offset when the bar moves the content (a drag or a page), for a view that draws from its
    /// own state or is cached: it notifies itself, where a window refresh alone wouldn't reach it.
    pub fn on_scroll(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_scroll = Some(Rc::new(handler));
        self
    }
}

/// The thumb's left edge and width in a `track` px track for `offset` of `max`, the pane being `viewport` of
/// `content`.
pub(crate) fn thumb(track: f32, offset: f32, viewport: f32, content: f32) -> (f32, f32) {
    if content <= 0. || viewport >= content {
        return (0., track);
    }
    let width = (track * viewport / content).clamp(MIN_THUMB.min(track), track);
    let max = content - viewport;
    let left = if max > 0. { (track - width) * (offset / max).clamp(0., 1.) } else { 0. };
    (left, width)
}

impl RenderOnce for HScrollBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let scroll = self.scroll.clone();
        let shown = scroll.can_scroll();
        let value: SharedString = if shown {
            format!("{:.0} of {:.0} px", scroll.offset(), scroll.max_offset()).into()
        } else {
            "fits".into()
        };
        // The thumb is quiet at rest and firms up under the pointer or while dragged. A contrast theme keeps it solid.
        let forced = crate::theme::forced_colors(cx);
        let track_colour = p.border.with_alpha(0.35).hsla();
        let (rest_colour, held_colour) =
            if forced { (p.border_strong.hsla(), p.fg.hsla()) } else { (p.border_strong.with_alpha(0.7).hsla(), p.subtle.hsla()) };
        let on_scroll = self.on_scroll.clone();
        let bar = canvas(
            |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, _: &mut App| {
                if !scroll.can_scroll() {
                    return;
                }
                let track = f32::from(bounds.size.width);
                let (viewport, content) = (scroll.0.viewport.get(), scroll.0.content.get());
                let (left, width) = thumb(track, scroll.offset(), viewport, content);
                let y = bounds.origin.y + px((BAR - 4.) / 2.);
                window.paint_quad(fill(Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, px(4.))), track_colour).corner_radii(px(2.)));
                scroll.0.hover.set(hitbox.is_hovered(window));
                let held = scroll.0.hover.get() || scroll.0.drag.get().is_some();
                let thumb_bounds = Bounds::new(point(bounds.origin.x + px(left), y), size(px(width), px(4.)));
                window.paint_quad(fill(thumb_bounds, if held { held_colour } else { rest_colour }).corner_radii(px(2.)));
                let (down, moved, up, hovered) = (scroll.clone(), scroll.clone(), scroll.clone(), scroll.clone());
                let over = hitbox.clone();
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                    if phase == DispatchPhase::Bubble && hovered.0.hover.get() != over.is_hovered(window) {
                        window.refresh();
                    }
                });
                let (paged, dragged) = (on_scroll.clone(), on_scroll.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                        return;
                    }
                    cx.stop_propagation();
                    let x = f32::from(event.position.x - bounds.origin.x);
                    if x >= left && x <= left + width {
                        down.0.drag.set(Some((x, down.offset())));
                    } else {
                        // A press beside the thumb pages towards it.
                        let page = viewport.max(1.) * if x < left { -1. } else { 1. };
                        if down.scroll_by(page) {
                            window.refresh();
                            if let Some(f) = &paged {
                                f(down.offset(), window, cx);
                            }
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, _, window, cx| {
                    let Some((press, at)) = moved.0.drag.get() else { return };
                    if !event.dragging() {
                        moved.0.drag.set(None);
                        return;
                    }
                    let x = f32::from(event.position.x - bounds.origin.x);
                    let room = (track - width).max(1.);
                    if moved.set_offset(at + (x - press) / room * moved.max_offset()) {
                        window.refresh();
                        if let Some(f) = &dragged {
                            f(moved.offset(), window, cx);
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
                    if up.0.drag.take().is_some() {
                        window.refresh();
                    }
                });
            },
        )
        .size_full();
        div()
            .id(self.id)
            .role(Role::ScrollBar)
            .aria_label("Horizontal scroll bar")
            .aria_value(value)
            .test_support()
            .flex_1()
            .min_w_0()
            .h(px(BAR))
            .when_shown(shown)
            .child(bar)
    }
}

trait WhenShown: gpui_kit::Styled + Sized {
    fn when_shown(self, shown: bool) -> Self {
        if shown { self } else { self.invisible() }
    }
}

impl<E: gpui_kit::Styled> WhenShown for E {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_columns_in_view_and_the_buffer_are_built() {
        let widths = [100., 100., 100., 100., 100., 100.];
        // A 250 px pane at 0 with no buffer: columns 0..3 (the third half in view).
        assert_eq!(visible_columns(&widths, 0., 250., 0.), (0..3, 0., 300.));
        // Scrolled 220: columns 2..5, 200 px before.
        assert_eq!(visible_columns(&widths, 220., 250., 0.), (2..5, 200., 100.));
        // A buffer of 100 takes one more each side.
        assert_eq!(visible_columns(&widths, 220., 250., 100.), (1..6, 100., 0.));
        assert_eq!(visible_columns(&[], 0., 250., 0.), (0..0, 0., 0.));
    }

    #[test]
    fn the_offset_stays_within_the_content() {
        let s = HScroll::new();
        s.set_extent(200., 500.);
        assert!(s.can_scroll());
        assert!(s.set_offset(1000.));
        assert!((s.offset() - 300.).abs() < 0.01);
        // The content narrowing pulls the offset back.
        s.set_extent(200., 250.);
        assert!((s.offset() - 50.).abs() < 0.01);
        // Revealing a cell left of the pane scrolls to it; one in view moves nothing.
        assert!(s.reveal(0., 40.));
        assert!(!s.reveal(10., 40.));
    }

    #[test]
    fn the_thumb_is_at_least_24_px_and_tracks_the_offset() {
        assert_eq!(thumb(100., 0., 50., 10_000.), (0., 24.));
        let (left, width) = thumb(100., 50., 50., 100.);
        assert!((width - 50.).abs() < 0.01 && (left - 50.).abs() < 0.01);
        assert_eq!(thumb(100., 0., 200., 100.), (0., 100.));
    }
}
