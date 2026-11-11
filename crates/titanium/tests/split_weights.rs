//! `VerticalSplit::weights`: the seam starts at the top pane's share of the split's own height and follows the split when it grows.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px, size};
use titanium::prelude::*;
use titanium::shell::SeamHandle;
use titanium::theme::ThemeId;

struct Host {
    height: f32,
    handle: SeamHandle,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(400.)).h(px(self.height)).child(
            VerticalSplit::new("split", div().size_full(), div().size_full(), 100.).weights(3., 1.).track(&self.handle),
        )
    }
}

#[gpui_kit::test]
fn the_seam_sits_at_the_weights_share_of_the_measured_height_and_follows_a_resize(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let handle = SeamHandle::default();
    let seam_handle = handle.clone();
    let host = Rc::new(RefCell::new(None));
    let keep = host.clone();
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(400.), px(800.)) };
        gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |_, cx| {
                let entity = cx.new(|_| Host { height: 400., handle: seam_handle.clone() });
                *keep.borrow_mut() = Some(entity.clone());
                entity
            },
        )
        .expect("open test window")
        .0
    });
    let host = host.borrow().clone().expect("host");
    for _ in 0..4 {
        cx.update_window(window, |_, window, cx| window.render_frame(cx)).expect("window");
        cx.run_until_parked();
    }
    let at = handle.get().expect("seam");
    assert!((at - 300.).abs() < 2., "3 : 1 of 400 px is 300: {at}");
    host.update(cx, |h, cx| {
        h.height = 800.;
        cx.notify();
    });
    for _ in 0..4 {
        cx.update_window(window, |_, window, cx| window.render_frame(cx)).expect("window");
        cx.run_until_parked();
    }
    let at = handle.get().expect("seam");
    assert!((at - 600.).abs() < 2., "the split grew to 800 px, so the seam keeps its 3 : 1 share: {at}");
}
