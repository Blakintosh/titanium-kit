//! The status bar's trailing fields are separate elements with stable ids.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px, size};
use titanium::prelude::*;
use titanium::theme::ThemeId;

struct Bar;

impl Render for Bar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(700.)).child(
            StatusBar::new()
                .message("Castle.map")
                .right("Grid 8")
                .field(StatusField::new("camera", "Camera position", "(0, 0, 64)").min_width(120.))
                .field(StatusField::new("selection", "Selection", "3 brushes").tooltip("Selected brushes")),
        )
    }
}

#[gpui_kit::test]
fn each_trailing_field_is_found_by_its_id_and_reads_its_own_value(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(700.), px(100.)) };
        gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            |_, cx| cx.new(|_| Bar),
        )
        .expect("open test window")
        .0
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let camera = window.find("status-field-camera");
        assert_eq!((camera.label(), camera.value()), (Some("Camera position"), Some("(0, 0, 64)")));
        assert!(camera.bounds().size.width >= px(120.));
        let selection = window.find("status-field-selection");
        assert_eq!((selection.label(), selection.value()), (Some("Selection"), Some("3 brushes")));
        assert!(camera.bounds().right() <= selection.bounds().left(), "fields keep their order, left to right");
        assert_eq!(window.find("status-bar").value(), Some("Castle.map"), "the bar still reads its message");
    })
    .expect("window");
}
