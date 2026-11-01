//! What a split's resize handle looks like: base owns the band, the cursor and the drag. The divider rests as a
//! hairline and answers the pointer with a pill that grows and firms up as the pointer engages it (available, held,
//! dragged).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{ResizeHandleContext, ResizeHandleRenderer, ResizeHandleState, Transition, transition};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Axis, ElementId, IntoElement, ParentElement as _, Pixels, Styled as _, Window, deferred, div, px};

use crate::theme::Theme;

const THICKNESS: Pixels = px(3.);

/// A vertical split (panes stacked) with Titanium's handle.
pub(crate) fn v_resizable(id: impl Into<ElementId>) -> gpui_kit::base::ResizablePanelGroup {
    gpui_kit::base::v_resizable(id).with_handle_appearance(appearance())
}

fn appearance() -> ResizeHandleRenderer {
    Rc::new(|handle, window, cx| Some(render(handle, window, cx)))
}

fn indicator(state: ResizeHandleState) -> (Pixels, f32) {
    match state {
        ResizeHandleState::Idle => (px(0.), 0.),
        ResizeHandleState::Hovered => (px(20.), 0.35),
        ResizeHandleState::Pressed => (px(28.), 0.6),
        ResizeHandleState::Dragging => (px(44.), 0.9),
    }
}

pub(crate) fn render(handle: &ResizeHandleContext, window: &mut Window, cx: &mut App) -> AnyElement {
    let p = Theme::get(cx).palette;
    let axis = handle.axis();
    let (target_length, target_opacity) = indicator(handle.state());
    let mut policy = Transition::new(Duration::from_millis(120));
    if let Ok(easing) = gpui_kit::base::Easing::cubic_bezier(0.2, 0.0, 0.0, 1.0) {
        policy = policy.easing(easing);
    }
    // Both are sampled every frame, so a resting handle costs nothing and the next hover starts from rest.
    let length = transition("resizable-handle-indicator-length", target_length, policy.clone(), window, cx);
    let opacity = transition("resizable-handle-indicator-opacity", target_opacity, policy, window, cx);

    div()
        .flex_none()
        .flex()
        .bg(p.border.hsla())
        .map(|line| match axis {
            Axis::Horizontal => line.w(px(1.)).h_full().items_center(),
            _ => line.h(px(1.)).w_full().items_start().justify_center(),
        })
        .when(length > px(0.5), |line| {
            let pill = div().flex_none().rounded(px(9999.)).bg(p.muted.hsla()).opacity(opacity).map(|pill| match axis {
                Axis::Horizontal => pill.w(THICKNESS).h(length).ml((THICKNESS - px(1.)) * -0.5),
                _ => pill.h(THICKNESS).w(length).mt((THICKNESS - px(1.)) * -0.5),
            });
            // A handle at a container's edge would lose the pill's outer pixel to the container's clip; deferring the
            // pill, only while it is up, keeps it.
            line.child(match handle.edge() {
                Some(_) => deferred(pill).into_any_element(),
                None => pill.into_any_element(),
            })
        })
        .into_any_element()
}
