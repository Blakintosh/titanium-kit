//! Behaviour of the line-list editors (AP-LINE-03 to -15, AP-PROP-19 to -23, -69, -72): reference items with their ⚠,
//! the table-cell summary and its popup, and the material slots' Replace button. Each runs a real component in a
//! headless window.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, Focusable as _, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Task, TestAppContext,
    Window, div, px, size,
};
use titanium::prelude::*;
use titanium::theme::ThemeId;

fn open<V: Render>(cx: &mut TestAppContext, build: impl FnOnce(&mut Window, &mut gpui_kit::App) -> Entity<V>) -> AnyWindowHandle {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(700.), px(400.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            build,
        )
        .expect("open test window");
        window
    })
}

fn materials() -> ItemEditor {
    let source: RefSource = Rc::new(|_, _, _| Task::ready(vec![RefSuggestion::new("mtl_body", "gun")]));
    let check: ItemChecker = Rc::new(|name, _| ItemCheck {
        problem: (name == "ghost").then(|| "No material named ‘ghost’".into()),
        can_open: name != "ghost",
    });
    ItemEditor::Reference { kind: None, type_name: "material".into(), source, check }
}

struct Host {
    list: Entity<LineListEditor>,
}

type Changes = Rc<RefCell<Vec<Vec<LineItem>>>>;

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(500.)).child(self.list.clone())
    }
}

fn host(cx: &mut TestAppContext, items: Vec<LineItem>) -> (AnyWindowHandle, Changes, Entity<LineListEditor>) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let (sink, kept) = (changes.clone(), Rc::new(RefCell::new(None)));
    let keep = kept.clone();
    let window = open(cx, move |window, cx| {
        let list = cx.new(|cx| {
            let mut list = LineListEditor::lines("Materials", "Add a material", items, window, cx);
            list.set_editors(vec![materials()], window, cx);
            list
        });
        *keep.borrow_mut() = Some(list.clone());
        cx.subscribe(&list, move |_, event: &LineListEvent, _| {
            let LineListEvent::Change(items) = event;
            sink.borrow_mut().push(items.clone());
        })
        .detach();
        cx.new(|_| Host { list })
    });
    let list = kept.borrow().clone().expect("list");
    (window, changes, list)
}

#[gpui_kit::test]
fn ap_line_03_material_items_are_references_with_a_warning_for_a_missing_one(cx: &mut TestAppContext) {
    let (window, _, _) = host(cx, vec![LineItem::line("mtl_body"), LineItem::line("ghost")]);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find(("line", 0usize)).is_some());
        assert!(window.within(("line", 0usize)).try_find("problem").is_none(), "a loaded material has no ⚠");
        assert_eq!(
            window.within(("line", 1usize)).find("problem").label(),
            Some("No material named ‘ghost’"),
            "a missing one has a ⚠ beside ▾ saying so"
        );
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_line_04_05_an_item_added_is_trimmed_and_an_emptied_one_is_removed(cx: &mut TestAppContext) {
    let (window, changes, list) = host(cx, vec![LineItem::line("mtl_body")]);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        list.update(cx, |l, cx| l.focus_first(window, cx));
        // Down to the Add field; typing a name and Enter adds it, keeping the keyboard in the Add field.
        window.press("down", cx);
        window.input("  mtl_glass ", cx);
        window.press("enter", cx);
    })
    .expect("window");
    cx.run_until_parked();
    let names = |items: &Vec<LineItem>| items.iter().map(|i| i.text.to_string()).collect::<Vec<_>>();
    assert_eq!(changes.borrow().last().map(names), Some(vec!["mtl_body".to_owned(), "mtl_glass".to_owned()]));
    cx.update_window(window, |_, window, cx| {
        assert!(list.read(cx).has_focus(window, cx), "the keyboard stays in the Add field");
        assert_eq!(list.read(cx).debug_texts(cx), ["mtl_body", "mtl_glass", ""], "the Add field is empty again");
        // Up to the last item, clear it and Enter: the emptied item is removed.
        window.press("up", cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
        window.press("enter", cx);
    })
    .expect("window");
    cx.run_until_parked();
    assert_eq!(changes.borrow().last().map(names), Some(vec!["mtl_body".to_owned()]));
}

struct Cell {
    summary: Entity<LineSummary>,
}

impl Render for Cell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(300.)).mt(px(20.)).child(self.summary.clone())
    }
}

#[gpui_kit::test]
fn ap_line_10_a_cell_is_a_summary_that_opens_the_list_and_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let kept = Rc::new(RefCell::new(None));
    let keep = kept.clone();
    let window = open(cx, move |window, cx| {
        let list = cx.new(|cx| {
            let mut list = LineListEditor::lines("Tags", "Add a tag", vec![LineItem::line("tag_a"), LineItem::line("tag_b")], window, cx);
            list.set_max_rows(8, cx);
            list
        });
        let summary = cx.new(|cx| {
            let mut s = LineSummary::new(list, false, window, cx);
            s.set_summary("2 tags", "tag_a\ntag_b", cx);
            s
        });
        *keep.borrow_mut() = Some(summary.clone());
        cx.new(|_| Cell { summary })
    });
    let summary = kept.borrow().clone().expect("summary");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("line-summary").label(), Some("2 tags"));
        assert!(window.try_find("line-popup").is_none());
        window.click("line-summary", cx);
        window.render_frame(cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(summary.read(cx).is_open());
        let popup = window.find("line-popup").bounds();
        assert_eq!(f32::from(popup.size.width), 360., "a list of lines is 360 px wide");
        assert!(summary.read(cx).editor().read(cx).has_focus(window, cx), "the keyboard is on the first item");
        // Esc closes it and the summary has the keyboard again.
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(!summary.read(cx).is_open());
        assert!(window.try_find("line-popup").is_none());
        assert!(summary.read(cx).focus_handle(cx).is_focused(window));
        // Enter on the summary opens it again.
        window.press("enter", cx);
        window.render_frame(cx);
        assert!(summary.read(cx).is_open());
    })
    .expect("window");
}

struct Slots {
    list: Entity<SlotList>,
}

impl Render for Slots {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(600.)).child(self.list.clone())
    }
}

#[gpui_kit::test]
fn ap_line_15_the_replace_button_is_the_slots_tab_stop_and_delete_resets(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let kept = Rc::new(RefCell::new(None));
    let keep = kept.clone();
    let window = open(cx, move |_, cx| {
        let source: RefSource = Rc::new(|_, _, _| Task::ready(vec![RefSuggestion::new("mtl_a", "gun")]));
        let slots = vec![
            Slot { surface: "mtl_one".into(), replacement: Some("mtl_two".into()), exists: true },
            Slot { surface: "mtl_three".into(), replacement: None, exists: true },
        ];
        let list = cx.new(|cx| SlotList::new("Skin override", None, source, slots, cx));
        *keep.borrow_mut() = Some(list.clone());
        cx.subscribe(&list, move |_, event: &SlotEvent, _| sink.borrow_mut().push(event.clone())).detach();
        cx.new(|_| Slots { list })
    });
    let list = kept.borrow().clone().expect("list");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        // Tab reaches the first slot's Replace button, then the second's.
        window.focus_next(cx);
        assert_eq!(list.read(cx).focused_slot(window), Some(0), "Replace is the slot's tab stop");
        // ↓ walks to the next slot's button.
        window.press("down", cx);
        assert_eq!(list.read(cx).focused_slot(window), Some(1));
        window.press("up", cx);
        assert_eq!(list.read(cx).focused_slot(window), Some(0));
        // Delete uses the model's material again.
        window.press("delete", cx);
        // The swatch and name of an existing material open it.
        assert!(window.try_find(("slot-face", 0usize)).is_some());
    })
    .expect("window");
    cx.run_until_parked();
    assert_eq!(events.borrow().last(), Some(&SlotEvent::Set { surface: "mtl_one".into(), replacement: None }));
}
