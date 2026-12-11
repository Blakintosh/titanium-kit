//! The drop-down list a field opens below itself (a reference's suggestions, a choice's options): ten lines, its
//! own fractional wheel scrolling, and the card it sits on. The list never takes the keyboard: the field keeps it
//! and moves the highlight.

use std::ops::Range;

use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, ScrollDelta, ScrollEvent,
    Styled as _, anchored, deferred, div, px,
};

use crate::elevation::{Elevate as _, Elevation};
use crate::tokens::Radius;

/// One line's height.
pub(crate) const LINE: f32 = 24.;
/// Lines shown at once.
pub(crate) const LINES: usize = 10;

/// Where a list of `len` lines is scrolled to: the top line, with a fraction, so a precision wheel or a touchpad
/// moves it smoothly instead of a line at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ListScroll {
    pub top: f32,
}

impl ListScroll {
    fn max_top(len: usize) -> f32 {
        len.saturating_sub(LINES) as f32
    }

    /// The wheel moved by `lines` (positive is up, as GPUI reports it).
    pub fn wheel(&mut self, lines: f32, len: usize) {
        self.top = (self.top - lines).clamp(0., Self::max_top(len));
    }

    /// Scrolls the least that shows line `index`.
    pub fn reveal(&mut self, index: usize, len: usize) {
        let i = index as f32;
        if i < self.top {
            self.top = i;
        } else if i + 1. > self.top + LINES as f32 {
            self.top = i + 1. - LINES as f32;
        }
        self.top = self.top.clamp(0., Self::max_top(len));
    }

    /// Puts line `index` in the middle of the list (as near as the ends allow).
    pub fn centre(&mut self, index: usize, len: usize) {
        self.top = (index as f32 - (LINES / 2) as f32).clamp(0., Self::max_top(len));
    }

    /// The lines to draw (one more than fit, for the part-line at the bottom) and how far up to shift them.
    pub fn visible(&self, len: usize) -> (Range<usize>, f32) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let first = (self.top.max(0.).floor() as usize).min(len);
        let offset = (self.top - first as f32) * LINE;
        (first..(first + LINES + 1).min(len), offset)
    }
}

/// How many lines a wheel event moves. Windows already reports its notches as lines (three per notch by default);
/// pixel deltas (touchpads) count in line heights.
pub(crate) fn wheel_lines(event: &ScrollEvent) -> f32 {
    match event.delta {
        ScrollDelta::Lines(p) => p.y,
        ScrollDelta::Pixels(p) => f32::from(p.y) / LINE,
    }
}

/// How far a drop-down's lines sit in from its rim, all round: a line's highlight is an inset rounded fill
/// ([`row_radius`]), as a menu's is, and never meets the card's rounded corner.
pub(crate) const INSET: f32 = 4.;

/// The radius of a line's highlight inside a drop-down or menu.
pub(crate) fn row_radius() -> gpui_kit::Pixels {
    Radius::Xs.px()
}

/// The card a drop-down sits on: the popover plane (overlay fill, rim, radius, shadow), its lines inset from the rim,
/// and it stops clicks reaching what is under it. GPUI clips to the rectangle, not the radius: the inset is what keeps
/// a line's fill out of the corners.
pub(crate) fn card(cx: &App) -> Div {
    div().occlude().flex().flex_col().p(px(INSET)).elevated(Elevation::Popover, cx).overflow_hidden()
}

/// The visible window of a list's lines: `rows` are the lines from `visible().0`, shifted up by the fraction.
pub(crate) fn window(rows: Vec<AnyElement>, offset: f32, len: usize) -> Div {
    let shown = len.min(LINES) as f32;
    div().h(px(shown * LINE)).overflow_hidden().child(div().relative().top(px(-offset)).flex().flex_col().children(rows))
}

/// Floats `card` 2 px below the element it's placed in (which must be `relative`), over everything else, kept on
/// screen. Its priority is the suggestion popup's (`suggest_popup`): a field in a dialog lists over the dialog, not
/// under it.
pub(crate) fn below(card: impl IntoElement) -> impl IntoElement {
    div().absolute().top_full().left_0().child(
        deferred(
            anchored().snap_to_window_with_margin(px(8.)).child(crate::tokens::motion::enter("popup-enter", div().mt(px(2.)).child(card))),
        )
        .with_priority(1_000_000),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_moves_by_fractions_and_stops_at_the_ends() {
        let mut s = ListScroll::default();
        s.wheel(-1.5, 30);
        assert!((s.top - 1.5).abs() < 1e-6);
        s.wheel(-100., 30);
        assert!((s.top - 20.).abs() < 1e-6);
        s.wheel(100., 30);
        assert!(s.top.abs() < 1e-6);
        // A list that fits never scrolls.
        s.wheel(-3., 8);
        assert!(s.top.abs() < 1e-6);
    }

    #[test]
    fn reveal_scrolls_the_least_and_centre_centres() {
        let mut s = ListScroll::default();
        s.reveal(12, 50);
        assert!((s.top - 3.).abs() < 1e-6);
        s.reveal(5, 50);
        assert!((s.top - 3.).abs() < 1e-6);
        s.reveal(1, 50);
        assert!((s.top - 1.).abs() < 1e-6);
        s.centre(25, 50);
        assert!((s.top - 20.).abs() < 1e-6);
        s.centre(48, 50);
        assert!((s.top - 40.).abs() < 1e-6);
        let (range, offset) = ListScroll { top: 2.5 }.visible(50);
        assert_eq!(range, 2..13);
        assert!((offset - 12.).abs() < 1e-6);
    }
}
