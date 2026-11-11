//! `ColumnHeader`'s handles report the width a drag takes a column to, and a `ListRow` with a title width keeps its trailing cell under the next column.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, InteractiveElement as _, IntoElement, TestSupportExt as _, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, point, px, size};
use titanium::prelude::*;
use titanium::theme::ThemeId;

struct Host {
    seen: Rc<RefCell<Vec<(usize, f32)>>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let seen = self.seen.clone();
        div()
            .w(px(500.))
            .child(ColumnHeader::new("hdr", ["Graph", "Curves"], [180., 120.]).range(40., 300.).on_resize(move |i, w, _, _| seen.borrow_mut().push((i, w))))
            .child(ListRow::new("row", "scale").compact().title_width(180.).trailing(div().id("cell").test_support().w(px(50.))))
    }
}

#[gpui_kit::test]
fn a_drag_on_a_handle_reports_the_clamped_width_and_the_row_follows_the_widths(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(500.), px(200.)) };
        gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |_, cx| cx.new(|_| Host { seen: sink }),
        )
        .expect("open test window")
        .0
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let handle = window.find("hdr-handle-0").bounds().center();
        let first = window.find("hdr-column-0").bounds();
        assert!((f32::from(first.size.width) - 180.).abs() < 1., "the first column is its width: {first:?}");
        // The row's trailing cell starts where the second column's caption does: both sit one gap after the first column.
        let second = window.find("hdr-column-1").bounds();
        let cell = window.find("cell").bounds();
        assert!((f32::from(cell.left()) - f32::from(second.left())).abs() < 1., "{cell:?} {second:?}");
        window.drag(handle, point(handle.x + px(40.), handle.y), cx);
        assert!(seen.borrow().iter().any(|(i, w)| *i == 0 && (*w - 220.).abs() < 6.), "dragged 40 px right: {:?}", seen.borrow());
        window.drag(handle, point(handle.x + px(400.), handle.y), cx);
        assert!(seen.borrow().iter().all(|(_, w)| (40. ..=300.).contains(w)), "within the range: {:?}", seen.borrow());
    })
    .expect("window");
}

#[test]
fn a_width_is_clamped_to_the_range_and_whole_pixels() {
    assert_eq!(clamp_column_width(5000., 24., 800.), 800.);
    assert_eq!(clamp_column_width(3., 24., 800.), 24.);
    assert_eq!(clamp_column_width(150.4, 24., 800.), 150.);
}
