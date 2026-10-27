//! `VerticalSplit`'s seam: the app reads it as it moves and puts it back.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, point, px, size};
use titanium::prelude::*;
use titanium::shell::SeamHandle;
use titanium::theme::ThemeId;

struct Host {
    wanted: f32,
    handle: SeamHandle,
    seen: Rc<RefCell<Vec<f32>>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let seen = self.seen.clone();
        let handle = self.handle.clone();
        div().w(px(400.)).h(px(600.)).child(
            VerticalSplit::new("split", div().size_full(), div().size_full(), 250.)
                .seam(self.wanted)
                .track(&handle)
                .on_change(move |h, _, _| seen.borrow_mut().push(h)),
        )
    }
}

#[gpui_kit::test]
fn the_seam_is_reported_when_dragged_and_restored_when_asked(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let handle = SeamHandle::default();
    let seam_handle = handle.clone();
    let sink = seen.clone();
    let host = Rc::new(RefCell::new(None));
    let keep = host.clone();
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(400.), px(600.)) };
        gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |_, cx| {
                let entity = cx.new(|_| Host { wanted: 250., handle: seam_handle.clone(), seen: sink });
                *keep.borrow_mut() = Some(entity.clone());
                entity
            },
        )
        .expect("open test window")
        .0
    });
    let host = host.borrow().clone().expect("host");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(handle.get(), Some(250.));
        let seam = window.find("split-seam").bounds();
        window.drag(point(seam.center().x, seam.center().y + px(3.)), point(seam.center().x, seam.center().y + px(103.)), cx);
        window.render_frame(cx);
        let now = handle.get().expect("seam");
        assert!((now - 350.).abs() < 6., "dragged 100 px down: {now}");
        assert!(seen.borrow().last().is_some_and(|h| (h - now).abs() < 0.5), "reported {:?}", seen.borrow());
    })
    .expect("window");

    // Asking for another height moves the seam and says so; asking for the same one again leaves a drag alone.
    host.update(cx, |h, cx| {
        h.wanted = 300.;
        cx.notify();
    });
    cx.update_window(window, |_, window, cx| window.render_frame(cx)).expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(handle.get(), Some(300.));
        assert_eq!(seen.borrow().last().copied(), Some(300.));
    })
    .expect("window");
}
