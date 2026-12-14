//! `DataGrid::editing`: the open cell's field fills the cell, and a press in it stays in it (the row's click never runs, the field takes focus); a press on any
//! other cell still reaches its row.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, point, px, size};
use titanium::prelude::*;
use titanium::theme::ThemeId;

struct Host {
    grid: GridState,
    input: Entity<TextInput>,
    clicks: Rc<RefCell<Vec<usize>>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (input, clicks) = (self.input.clone(), self.clicks.clone());
        div().size_full().child(
            DataGrid::new("grid", "Cells", &self.grid, 2, 120., vec![130., 130.])
                .row_height(30.)
                .cell(move |r, c, _, _| {
                    if (r, c) == (0, 0) {
                        TextField::new(&input).mono().accessible_name("name").into_any_element()
                    } else {
                        text(Text::Mono, format!("{r}:{c}")).into_any_element()
                    }
                })
                .cell_names(|r, c, _| format!("{r}:{c}").into())
                .editing(Some((0, 0)))
                .on_row_click(move |r, _, _| clicks.borrow_mut().push(r)),
        )
    }
}

#[gpui_kit::test]
fn the_open_cell_editor_fills_its_cell_and_keeps_its_presses_from_the_row(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let sink = clicks.clone();
    let (window, host) = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(600.), px(300.)) };
        let window = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |window, cx| {
                cx.new(|cx| {
                    let input = cx.new(|cx| text_input("name", window, cx));
                    Host { grid: GridState::new(), input, clicks: sink }
                })
            },
        )
        .expect("open test window");
        (window.0, window.1)
    });
    let input = cx.update(|cx| host.read(cx).input.clone());
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let cell = window.find("cell-0-0").bounds();
        let editor = window.find("cell-editor-0-0").bounds();
        // The cell's 6 px padding either side and its hairline: the editor is the rest of the 130 px.
        assert!(f32::from(editor.size.width) >= 130. - 14., "the editor fills its cell: {editor:?} in {cell:?}");
        let field = window.within("cell-editor-0-0").find_by_label("name").bounds();
        assert!(f32::from(field.size.width) >= 130. - 14., "and so does its field: {field:?}");

        // A press on the field: the field has it, the row never sees a click.
        window.click_at("cell-editor-0-0", point(field.size.width - px(8.), field.size.height / 2.), cx);
        window.render_frame(cx);
        assert!(input.read(cx).focus_handle(cx).is_focused(window), "the press put the caret in the field");
        assert!(window.find("cell-editor-0-0").bounds().size.width > px(0.), "the editor is still drawn");
    })
    .expect("window");
    assert!(clicks.borrow().is_empty(), "no row click from a press in the editor: {:?}", clicks.borrow());

    cx.update_window(window, |_, window, cx| {
        // The other cell of the same row, and a cell of the next row: each reaches its row.
        window.click("cell-0-1", cx);
        window.click("cell-1-0", cx);
    })
    .expect("window");
    assert_eq!(*clicks.borrow(), [0, 1], "a press outside the editor is the row's click");
}
