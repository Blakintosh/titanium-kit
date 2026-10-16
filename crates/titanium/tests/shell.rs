//! Behaviour of the Apex shell parts that the stories can't show by themselves: the tab strip's mouse and key
//! handling, and the chip search field's Backspace, Esc and Down. Each runs a real component in a headless window.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::{TestWindowExt as _, ElementSnapshot};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px, size,
};
use titanium::prelude::*;
use titanium::theme::ThemeId;

fn open<V: Render>(cx: &mut TestAppContext, build: impl FnOnce(&mut Window, &mut gpui_kit::App) -> Entity<V>) -> AnyWindowHandle {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(700.), px(300.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            build,
        )
        .expect("open test window");
        window
    })
}

fn middle_click(window: &mut Window, at: ElementSnapshot, cx: &mut gpui_kit::App) {
    let position = at.bounds().center();
    let modifiers = Modifiers::default();
    window.dispatch_event(gpui_kit::PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
    let button = MouseButton::Middle;
    window.dispatch_event(
        gpui_kit::PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }),
        cx,
    );
    window.dispatch_event(gpui_kit::PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }), cx);
    window.render_frame(cx);
}

struct Tabs {
    events: Rc<RefCell<Vec<TabEvent>>>,
    selected: usize,
}

impl Render for Tabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let events = self.events.clone();
        let tabs = vec![Tab::new("zm_castle_banner"), Tab::new("ar_standard_t7").preview(true), Tab::new("lmg_standard").changed(true)];
        div().w(px(700.)).child(TabStrip::new("tabs", "Open assets", tabs, self.selected).on_event(move |event, _, cx| {
            events.borrow_mut().push(event);
            if let TabEvent::Select(i) = event {
                me.update(cx, |s, cx| {
                    s.selected = i;
                    cx.notify();
                });
            }
        }))
    }
}

#[gpui_kit::test]
fn tabs_select_close_and_walk_with_the_keyboard(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let window = open(cx, move |_, cx| cx.new(|_| Tabs { events: sink, selected: 0 }));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let strip = window.find("tabs");
        assert_eq!(strip.role(), Some(gpui_kit::Role::TabList));
        assert_eq!(window.find(("tab", 0usize)).selected(), Some(true));
        assert_eq!(window.find(("tab", 1usize)).role(), Some(gpui_kit::Role::Tab));

        // A click selects; the focused strip then answers the arrows, Home and End.
        window.click(("tab", 1usize), cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Select(1)));
        window.within("tabs").press("right", cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Select(2)));
        window.within("tabs").press("right", cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Select(2)), "the last tab stays the last");
        window.within("tabs").press("home", cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Select(0)));
        window.within("tabs").press("end", cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Select(2)));
        window.within("tabs").press("enter", cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Select(2)));

        // The mouse: middle-click closes; the selected tab's ✕ closes; an unselected tab's ✕ is hover-only
        // but its click still lands.
        middle_click(window, window.find(("tab", 1usize)), cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Close(1)));
        window.click(("tab-close", 2usize), cx);
        assert_eq!(events.borrow().last(), Some(&TabEvent::Close(2)));

        // The marks have names a screen reader and Chase can find.
        assert_eq!(window.find(("tab-changed", 2usize)).label(), Some("Changed this session"));
    })
    .expect("window");
}

struct Chips {
    input: Entity<TextInput>,
    events: Rc<RefCell<Vec<ChipEvent>>>,
}

impl Render for Chips {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let events = self.events.clone();
        div().w(px(700.)).child(
            ChipSearchField::new(
                "search",
                "Search assets",
                &self.input,
                vec![Chip::new("type: weapon", "Remove type:weapon"), Chip::new("gdt: castle", "Remove gdt:castle")],
            )
            .on_event(move |event, _, _| events.borrow_mut().push(event)),
        )
    }
}

#[gpui_kit::test]
fn chips_backspace_escape_and_down_report_to_the_app(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let mut input = None;
    let window = open(cx, |window, cx| {
        let state = cx.new(|cx| text_input("Name, or type: gdt: prop: is:", window, cx));
        input = Some(state.clone());
        cx.new(|_| Chips { input: state, events: sink })
    });
    let input = input.expect("input");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let names: Vec<_> = (0..2).map(|i| window.find(("chip-remove", i as usize)).label().map(str::to_string)).collect();
        assert_eq!(names, [Some("Remove type:weapon".to_string()), Some("Remove gdt:castle".to_string())]);

        // Caret at the start of an empty box: Backspace removes the last chip.
        input.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        window.within("search").press("backspace", cx);
        assert_eq!(events.borrow().last(), Some(&ChipEvent::Remove(1)));

        // With text in the box and the caret after it, Backspace is ordinary editing.
        events.borrow_mut().clear();
        input.update(cx, |s, cx| s.replace_all("abc", window, cx));
        window.render_frame(cx);
        window.within("search").press("backspace", cx);
        assert!(events.borrow().is_empty(), "{:?}", events.borrow());
        assert_eq!(input.read(cx).value().as_ref(), "ab");

        // Esc empties the text and tells the app; Down hands focus out; the ✕ removes its own chip.
        window.within("search").press("escape", cx);
        assert_eq!(events.borrow().last(), Some(&ChipEvent::Clear));
        assert_eq!(input.read(cx).value().as_ref(), "");
        window.within("search").press("down", cx);
        assert_eq!(events.borrow().last(), Some(&ChipEvent::FocusOut));
        window.click(("chip-remove", 0usize), cx);
        assert_eq!(events.borrow().last(), Some(&ChipEvent::Remove(0)));
    })
    .expect("window");
}

struct MenuRow {
    focus: gpui_kit::FocusHandle,
    pressed: Rc<RefCell<Vec<gpui_kit::Point<gpui_kit::Pixels>>>>,
}

impl Render for MenuRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::{InteractiveElement as _, TestSupportExt as _};
        let pressed = self.pressed.clone();
        div().w(px(400.)).child(
            div()
                .id("row")
                .test_support()
                .track_focus(&self.focus)
                .h(px(32.))
                .w_full()
                .menu_keys(MenuPoint::FromRight(20.))
                .on_mouse_down(MouseButton::Right, move |e, _, _| pressed.borrow_mut().push(e.position)),
        )
    }
}

#[gpui_kit::test]
fn menu_keys_right_click_the_element_where_asked(cx: &mut TestAppContext) {
    let pressed = Rc::new(RefCell::new(Vec::new()));
    let sink = pressed.clone();
    let handle = Rc::new(RefCell::new(None));
    let keep = handle.clone();
    let window = open(cx, move |_, cx| {
        let focus = cx.focus_handle();
        *keep.borrow_mut() = Some(focus.clone());
        cx.new(|_| MenuRow { focus, pressed: sink })
    });
    let focus = handle.borrow().clone().expect("focus");
    cx.update_window(window, |_, window, cx| {
        focus.focus(window, cx);
        window.render_frame(cx);
        window.within("row").press("shift-f10", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("row").press("menu", cx);
        window.within("row").press("ctrl-shift-f10", cx);
    })
    .expect("window");
    cx.run_until_parked();
    let pressed = pressed.borrow();
    assert_eq!(pressed.len(), 2, "Shift+F10 and the Menu key each open it; Ctrl+Shift+F10 doesn't");
    assert_eq!((f32::from(pressed[0].x), f32::from(pressed[0].y)), (380., 16.), "20 px in from the right, mid-height");
}

/// Kit's own components (menus, inputs, tables, selection) draw from Kit's theme; every Titanium theme points it at
/// its palette (Apex's AP-THEME-06: stock controls re-tinted to the tokens).
#[gpui_kit::test]
fn kit_theme_follows_every_titanium_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        titanium::init(ThemeId::Graphite, cx);
        for id in ThemeId::ALL {
            Theme::set(id, cx);
            let p = Theme::get(cx).palette;
            let kit = &gpui_kit::component::Theme::global(cx).colors;
            assert_eq!(kit.foreground, p.fg.hsla(), "{id:?}: text");
            assert_eq!(kit.popover, p.overlay.hsla(), "{id:?}: menus and popups");
            assert_eq!(kit.popover_foreground, p.fg.hsla(), "{id:?}: menu text");
            assert_eq!(kit.primary, p.accent.hsla(), "{id:?}: the accent is teal");
            assert_eq!(kit.ring, p.accent.hsla(), "{id:?}: focus");
            assert_eq!(kit.selection, p.accent.with_alpha(0.30).hsla(), "{id:?}: selection");
            assert_eq!(kit.muted_foreground, p.muted.hsla(), "{id:?}: placeholders");
            assert_eq!(kit.list_active, p.accent.with_alpha(0.15).hsla(), "{id:?}: the current row");
            assert_eq!(gpui_kit::component::Theme::global(cx).mode.is_dark(), id.is_dark(), "{id:?}: mode");
        }
    });
}

struct Bar;

impl Render for Bar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(700.)).child(TitleBar::new())
    }
}

/// Kit's caption buttons carry no role or name; the title bar names them (Apex's AP-WIN-05).
#[gpui_kit::test]
fn the_caption_buttons_have_names(cx: &mut TestAppContext) {
    let window = open(cx, |_, cx| cx.new(|_| Bar));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        for (id, name) in [("caption-minimize", "Minimize"), ("caption-maximize", "Maximize"), ("caption-close", "Close")] {
            let b = window.find(id);
            assert_eq!((b.role(), b.label()), (Some(gpui_kit::Role::Button), Some(name)), "{id}");
        }
        let (min, close) = (window.find("caption-minimize").bounds(), window.find("caption-close").bounds());
        assert!(min.right() <= close.left() && f32::from(close.right()) <= 700.5, "in Kit's order, inside the window");
    })
    .expect("window");
}

struct Lanes {
    focus: gpui_kit::FocusHandle,
    events: Rc<RefCell<Vec<titanium::notes::LanesPointer>>>,
}

impl Render for Lanes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use titanium::notes::{LanePill, LanesScene, NoteLanes};
        let pill = |key: &str, x: f32, selected: bool| LanePill { key: key.to_string().into(), x, y: 30., w: 60., h: 16., selected, ..Default::default() };
        let scene = LanesScene { width: 600., height: 80., pills: vec![pill("start", 100., false), pill("end", 300., true)], ..Default::default() };
        let events = self.events.clone();
        div().w(px(600.)).child(
            NoteLanes::new("lanes", "Notetracks timeline", "", scene, &self.focus)
                .on_pointer(move |e, _, _| events.borrow_mut().push(e))
                .menu(|_, _, _, _| Vec::new()),
        )
    }
}

/// 0.4.4's lanes only opened a note's menu for a right-click: the menu key's request had no point, so it found no
/// marker. Shift+F10 now opens the selected note's menu, as a right press on its pill would (Apex's AP-NOTE-18).
#[gpui_kit::test]
fn ap_note_fix_the_menu_key_opens_the_selected_notes_menu(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let (sink, handle) = (events.clone(), Rc::new(RefCell::new(None)));
    let keep = handle.clone();
    let window = open(cx, move |_, cx| {
        let focus = cx.focus_handle();
        *keep.borrow_mut() = Some(focus.clone());
        cx.new(|_| Lanes { focus, events: sink })
    });
    let focus = handle.borrow().clone().expect("focus");
    cx.update_window(window, |_, window, cx| {
        focus.focus(window, cx);
        window.render_frame(cx);
        window.within("lanes").press("shift-f10", cx);
    })
    .expect("window");
    cx.run_until_parked();
    let events = events.borrow();
    let context = events.iter().find_map(|e| match e {
        titanium::notes::LanesPointer::Context { x, y } => Some((*x, *y)),
        _ => None,
    });
    assert_eq!(context, Some((320., 38.)), "a right press 20 px into the selected pill, at its middle");
}
