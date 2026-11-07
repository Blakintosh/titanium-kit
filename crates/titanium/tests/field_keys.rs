//! The keys of the property editors (AP-PROP-05, -06, -08, -43, -54, -55, -59, -60, -61, -64, -65, -67): each runs a real
//! component in a headless window and presses keys at it, as the form would.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, EventEmitter, Focusable as _, IntoElement, ParentElement as _, Render,
    Styled as _, Task, TestAppContext, Window, div, px, size,
};
use titanium::prelude::*;
use titanium::theme::ThemeId;

fn open<V: Render>(cx: &mut TestAppContext, build: impl FnOnce(&mut Window, &mut gpui_kit::App) -> Entity<V>) -> AnyWindowHandle {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(700.), px(500.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            build,
        )
        .expect("open test window");
        window
    })
}

/// GPUI delivers focus and blur subscriptions only for an active platform window, and a test window starts inactive: a
/// test that watches `Focused` or `Blur` activates it first, in its own update, and lets the activation settle.
fn activate(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, _| window.activate_window()).expect("window");
    cx.run_until_parked();
}

/// One editor at a width, the way a form row holds it.
struct One<T: Render> {
    editor: Entity<T>,
    width: f32,
}

impl<T: Render> Render for One<T> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(self.width)).mt(px(20.)).child(self.editor.clone())
    }
}

/// What a component emitted, in order.
type Log<E> = Rc<RefCell<Vec<E>>>;

fn host<T, E>(
    cx: &mut TestAppContext,
    width: f32,
    make: impl FnOnce(&mut Window, &mut Context<T>) -> T + 'static,
) -> (AnyWindowHandle, Log<E>, Entity<T>)
where
    T: Render + EventEmitter<E>,
    E: Clone + 'static,
{
    let log: Log<E> = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    let kept = Rc::new(RefCell::new(None));
    let keep = kept.clone();
    let window = open(cx, move |window, cx| {
        let editor = cx.new(|cx| make(window, cx));
        cx.subscribe(&editor, move |_, event: &E, _| sink.borrow_mut().push(event.clone())).detach();
        *keep.borrow_mut() = Some(editor.clone());
        cx.new(|_| One { editor, width })
    });
    let editor = kept.borrow().clone().expect("editor");
    (window, log, editor)
}

// ── Number (AP-PROP-05, -06, -08, -43) ──────────────────────────────────────────────────────────────

fn number(cx: &mut TestAppContext, width: f32) -> (AnyWindowHandle, Log<ScrubEvent>, Entity<ScrubNumber>) {
    host(cx, width, |window, cx| ScrubNumber::new("Damage", "5", window, cx))
}

fn focus_number(window: AnyWindowHandle, field: &Entity<ScrubNumber>, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        field.read(cx).focus_handle(cx).focus(window, cx);
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_05_08_ctrl_arrows_step_by_modifier_and_are_continuous(cx: &mut TestAppContext) {
    let (window, log, field) = number(cx, 300.);
    focus_number(window, &field, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("ctrl-up", cx);
        window.press("ctrl-down", cx);
        window.press("ctrl-shift-up", cx);
        window.press("ctrl-alt-down", cx);
        // Plain arrows are the form's: nothing is emitted.
        window.press("up", cx);
        window.press("down", cx);
    })
    .expect("window");
    assert_eq!(
        *log.borrow(),
        [
            ScrubEvent::Step { steps: 1., continuous: true },
            ScrubEvent::Step { steps: -1., continuous: true },
            ScrubEvent::Step { steps: 10., continuous: true },
            ScrubEvent::Step { steps: -0.1, continuous: true },
        ],
        "Ctrl+arrows step (Shift x10, Alt x0.1), each continuous so undo merges the run; plain arrows emit nothing"
    );
}

#[gpui_kit::test]
fn ap_prop_05_enter_types_and_commits_and_esc_cancels(cx: &mut TestAppContext) {
    let (window, log, field) = number(cx, 300.);
    focus_number(window, &field, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("enter", cx);
        assert!(field.read(cx).is_typing(), "Enter starts typing");
        window.input("12", cx);
        window.press("enter", cx);
        assert!(!field.read(cx).is_typing(), "Enter commits and closes");
        // F2 starts typing too; Esc throws the typing away.
        window.press("f2", cx);
        assert!(field.read(cx).is_typing());
        window.input("99", cx);
        window.press("escape", cx);
        assert!(!field.read(cx).is_typing());
    })
    .expect("window");
    assert_eq!(*log.borrow(), [ScrubEvent::Commit("12".into()), ScrubEvent::Cancel]);
}

#[gpui_kit::test]
fn ap_prop_05_a_bare_digit_starts_typing_with_it(cx: &mut TestAppContext) {
    let (window, log, field) = number(cx, 300.);
    focus_number(window, &field, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("7", cx);
        assert!(field.read(cx).is_typing(), "a digit starts typing");
        assert_eq!(field.read(cx).typed_text(cx).as_deref(), Some("7"), "with that character, caret at the end");
        window.press("escape", cx);
        window.press("-", cx);
        assert!(field.read(cx).is_typing(), "a minus starts typing too");
        window.press("escape", cx);
        window.press("a", cx);
        assert!(!field.read(cx).is_typing(), "a letter does not");
    })
    .expect("window");
    assert_eq!(*log.borrow(), [ScrubEvent::Cancel, ScrubEvent::Cancel]);
}

#[gpui_kit::test]
fn ap_prop_05_arrows_while_typing_commit_step_and_reopen(cx: &mut TestAppContext) {
    let (window, log, field) = number(cx, 300.);
    focus_number(window, &field, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("enter", cx);
        window.input("3", cx);
        window.press("up", cx);
        assert!(field.read(cx).is_typing(), "the editor stays open on the stepped value");
    })
    .expect("window");
    assert_eq!(*log.borrow(), [ScrubEvent::Commit("3".into()), ScrubEvent::Step { steps: 1., continuous: true }]);
}

#[gpui_kit::test]
fn ap_prop_43_text_that_is_not_a_number_keeps_the_editor_open(cx: &mut TestAppContext) {
    let (window, log, field) = number(cx, 300.);
    focus_number(window, &field, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("enter", cx);
        window.input("abc", cx);
        window.press("enter", cx);
        assert!(field.read(cx).is_typing(), "it stays open, with a danger border");
        window.press("escape", cx);
        assert!(!field.read(cx).is_typing(), "Esc keeps the old value");
        // Empty or unchanged text commits nothing.
        window.press("enter", cx);
        window.press("enter", cx);
    })
    .expect("window");
    assert_eq!(*log.borrow(), [ScrubEvent::Cancel], "no commit for text that is not a number, nor for the unchanged value");
}

#[gpui_kit::test]
fn ap_prop_06_the_step_buttons_show_from_120_px_and_step_once_each(cx: &mut TestAppContext) {
    let (window, log, _) = number(cx, 300.);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("step-up").is_some() && window.try_find("step-down").is_some());
        window.click("step-up", cx);
        window.click("step-down", cx);
    })
    .expect("window");
    assert_eq!(
        *log.borrow(),
        [ScrubEvent::Step { steps: 1., continuous: false }, ScrubEvent::Step { steps: -1., continuous: false }],
        "a button click is one step and not a continuous edit"
    );
    let (narrow, _, _) = number(cx, 100.);
    cx.update_window(narrow, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("step-up").is_none(), "below 120 px the buttons hide");
    })
    .expect("window");
}

// ── Colour picker (AP-PROP-54, -55) ─────────────────────────────────────────────────────────────────

fn swatch(cx: &mut TestAppContext) -> (AnyWindowHandle, Log<ColorEvent>, Entity<ColorSwatch>) {
    host(cx, 200., |window, cx| ColorSwatch::new("Tint", [0.5, 0.5, 0.5, 1.], true, window, cx))
}

#[gpui_kit::test]
fn ap_prop_55_the_picker_opens_on_the_square_and_arrows_move_one_percent_or_ten(cx: &mut TestAppContext) {
    let (window, log, swatch) = swatch(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        swatch.read(cx).focus_handle(cx).focus(window, cx);
        window.press("enter", cx);
        window.render_frame(cx);
        assert!(window.try_find("picker").is_some(), "Enter opens the picker");
        window.press("right", cx);
        window.press("shift-right", cx);
        window.press("left", cx);
    })
    .expect("window");
    let events = log.borrow();
    assert_eq!(events.len(), 3, "each arrow press moves the colour");
    assert!(
        events.iter().all(|e| matches!(e, ColorEvent::Change { continuous: true, .. })),
        "a held key run is one undo step, so every arrow is a continuous edit"
    );
    let ColorEvent::Change { rgba: first, .. } = events[0];
    let ColorEvent::Change { rgba: second, .. } = events[1];
    // Grey 0.5 has no saturation: right adds 1 % saturation (the brightness holds), then 10 % more.
    assert!(first[0] > first[2] - 1e-6 && (first[0] - 0.5).abs() < 1e-6, "{first:?}");
    assert!((second[2] - 0.5).abs() < 0.2, "{second:?}");
}

#[gpui_kit::test]
fn ap_prop_54_escape_closes_the_picker_and_returns_to_the_swatch_and_a_click_right_after_does_not_reopen(cx: &mut TestAppContext) {
    let (window, _, swatch) = swatch(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        swatch.read(cx).focus_handle(cx).focus(window, cx);
        window.press("enter", cx);
        window.render_frame(cx);
        assert!(window.try_find("picker").is_some());
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("picker").is_none(), "Esc closes");
        assert!(swatch.read(cx).focus_handle(cx).is_focused(window), "and the keyboard is on the swatch");
        // The click that closes a picker is not a click to open it again.
        window.click("swatch", cx);
        window.render_frame(cx);
        assert!(window.try_find("picker").is_none(), "within 300 ms of closing it stays shut");
    })
    .expect("window");
}

// ── Reference field (AP-PROP-64, -65, -67) ───────────────────────────────────────────────────────────

/// Thirty models `mdl_00`..`mdl_29`, and a source that answers from them.
fn models() -> Vec<RefSuggestion> {
    (0..30).map(|i| RefSuggestion::new(format!("mdl_{i:02}"), "gun")).collect()
}

fn reference(cx: &mut TestAppContext, value: &'static str, assets: Vec<RefSuggestion>) -> (AnyWindowHandle, Log<RefEvent>, Entity<RefField>) {
    host(cx, 300., move |window, cx| {
        let source: RefSource = Rc::new(move |query, _, _| {
            Task::ready(match query {
                RefQuery::All => assets.clone(),
                RefQuery::Typed(text) => assets.iter().filter(|a| a.name.contains(text.as_ref())).cloned().collect(),
            })
        });
        RefField::new("Model", None, "xmodel", value, source, window, cx)
    })
}

fn settle(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    })
    .expect("window");
}

fn focus_ref(window: AnyWindowHandle, field: &Entity<RefField>, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        field.read(cx).focus_handle(cx).focus(window, cx);
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_64_alt_down_lists_every_asset_centred_on_the_current_value(cx: &mut TestAppContext) {
    let (window, _, field) = reference(cx, "mdl_15", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.press("alt-down", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open());
        assert!(window.try_find(("suggestion", 15usize)).is_some(), "the current value is in view");
        assert!(window.try_find(("suggestion", 0usize)).is_none(), "the top has scrolled away: it opens on the current value");
        assert_eq!(window.find(("suggestion", 15usize)).selected(), Some(true), "and it is the highlighted line");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_64_a_value_not_in_the_list_opens_where_it_would_sort(cx: &mut TestAppContext) {
    let (window, _, field) = reference(cx, "mdl_20x", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.press("f4", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, _cx| {
        // It would sort after mdl_20, line 21; the list is centred there and nothing is highlighted.
        assert!(window.try_find(("suggestion", 21usize)).is_some());
        assert!(window.try_find(("suggestion", 0usize)).is_none());
        assert!(!(0..30usize).any(|i| window.try_find(("suggestion", i)).and_then(|s| s.selected()) == Some(true)));
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_65_alt_down_and_f4_close_a_list_that_is_open_even_a_typed_one(cx: &mut TestAppContext) {
    let (window, _, field) = reference(cx, "", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.input("mdl_0", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open(), "typing lists the matches");
        window.press("alt-down", cx);
        assert!(!field.read(cx).is_list_open(), "Alt+Down on a typed list closes it; it does not open the full list");
        window.press("f4", cx);
    })
    .expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open(), "with none open, F4 lists every asset");
        window.press("f4", cx);
        assert!(!field.read(cx).is_list_open(), "and closes it");
        window.press("alt-down", cx);
    })
    .expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open());
        window.press("alt-up", cx);
        assert!(!field.read(cx).is_list_open(), "Alt+Up closes");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_65_only_an_exact_match_is_highlighted_and_pages_move_nine(cx: &mut TestAppContext) {
    let (window, log, field) = reference(cx, "", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.input("mdl_", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(!(0..30usize).any(|i| window.try_find(("suggestion", i)).and_then(|s| s.selected()) == Some(true)), "a partial name highlights nothing");
        window.press("down", cx);
        window.press("pagedown", cx);
        window.press("enter", cx);
    })
    .expect("window");
    settle(window, cx);
    // Down lands on line 0; a page moves 9 lines: line 9.
    assert_eq!(*log.borrow(), [RefEvent::Commit("mdl_09".into())]);
}

#[gpui_kit::test]
fn ap_prop_65_up_above_the_first_clears_the_highlight_and_enter_commits_what_was_typed(cx: &mut TestAppContext) {
    let (window, log, field) = reference(cx, "", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.input("mdl_1", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("down", cx);
        window.press("up", cx);
        window.press("enter", cx);
    })
    .expect("window");
    settle(window, cx);
    assert_eq!(*log.borrow(), [RefEvent::Commit("mdl_1".into())], "Enter never trades the typing for a guess");
}

#[gpui_kit::test]
fn ap_prop_65_escape_closes_the_list_and_a_second_one_puts_the_value_back(cx: &mut TestAppContext) {
    let (window, _, field) = reference(cx, "mdl_05", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.input("x", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open() || field.read(cx).typed_text(cx).is_some());
        window.press("escape", cx);
        assert!(!field.read(cx).is_list_open());
        assert!(field.read(cx).typed_text(cx).is_some(), "the first Esc keeps the typing");
        window.press("escape", cx);
        assert!(field.read(cx).typed_text(cx).is_none(), "the second goes back to the committed name");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_67_an_empty_list_says_what_is_missing(cx: &mut TestAppContext) {
    let (window, _, field) = reference(cx, "", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.input("zzz", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open(), "typing that matches nothing, in a type that has assets, says so");
        assert_eq!(window.find("message").label(), Some("No xmodel named ‘zzz’"));
        window.press("escape", cx);
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_67_a_type_with_no_assets_closes_silently_while_typing_and_says_so_when_asked_for_all(cx: &mut TestAppContext) {
    let (window, _, field) = reference(cx, "", Vec::new());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.input("abc", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(!field.read(cx).is_list_open(), "nothing to say while typing in a type with no assets");
        window.press("alt-down", cx);
    })
    .expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open());
        assert_eq!(window.find("message").label(), Some("No xmodel in the loaded GDTs"));
    })
    .expect("window");
}

// ── Suggest field (AP-PROP-59, -60, -61) ─────────────────────────────────────────────────────────────

fn suggest(cx: &mut TestAppContext, items: Vec<&'static str>) -> (AnyWindowHandle, Log<SuggestEvent>, Entity<SuggestField>) {
    host(cx, 300., move |window, cx| {
        let mut field = SuggestField::new("Bone", "tag_a", "", window, cx);
        let source: SuggestSource = Rc::new(move |_, _| {
            Task::ready(Suggested { items: items.iter().map(|i| (*i).into()).collect(), empty: "No bones to offer".into() })
        });
        field.set_source(Some(source), true, cx);
        field
    })
}

#[gpui_kit::test]
fn ap_prop_59_60_alt_down_and_f4_toggle_the_list_arrows_write_without_committing_and_enter_commits(cx: &mut TestAppContext) {
    let (window, log, field) = suggest(cx, vec!["tag_a", "tag_b", "tag_c"]);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        field.read(cx).focus_handle(cx).focus(window, cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.press("alt-down", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open(), "Alt+Down opens");
        window.press("f4", cx);
        assert!(!field.read(cx).is_list_open(), "F4 closes");
        window.press("f4", cx);
    })
    .expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open());
        window.press("down", cx);
        assert_eq!(field.read(cx).text(cx), "tag_b", "the arrow writes the highlighted value into the field");
    })
    .expect("window");
    assert!(log.borrow().is_empty(), "without committing it");
    cx.update_window(window, |_, window, cx| {
        window.press("enter", cx);
        assert!(!field.read(cx).is_list_open(), "Enter closes it after committing");
    })
    .expect("window");
    assert_eq!(*log.borrow(), [SuggestEvent::Commit("tag_b".into())]);
}

#[gpui_kit::test]
fn ap_prop_60_escape_closes_the_list_and_a_second_one_goes_back_to_the_value(cx: &mut TestAppContext) {
    let (window, log, field) = suggest(cx, vec!["tag_a", "tag_b", "tag_c"]);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        field.read(cx).focus_handle(cx).focus(window, cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.press("alt-down", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("down", cx);
        window.press("escape", cx);
        assert!(!field.read(cx).is_list_open());
        assert_eq!(field.read(cx).text(cx), "tag_b", "the first Esc only closes the list");
        window.press("escape", cx);
        assert_eq!(field.read(cx).text(cx), "tag_a", "the second puts the committed value back");
    })
    .expect("window");
    assert!(log.borrow().is_empty());
}

#[gpui_kit::test]
fn ap_prop_60_61_typing_filters_by_contains_in_a_card_at_least_180_px(cx: &mut TestAppContext) {
    let (window, _, field) = suggest(cx, vec!["tag_flash", "j_gun", "tag_eject", "j_mag"]);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        field.read(cx).focus_handle(cx).focus(window, cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.press("ctrl-a", cx);
        window.input("gun", cx);
    })
    .expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert!(field.read(cx).is_list_open(), "typing opens the list: {}", field.read(cx).text(cx));
        assert!(window.try_find(("suggestion", 0usize)).is_some());
        assert!(window.try_find(("suggestion", 1usize)).is_none(), "only the values containing the text");
        assert_eq!(window.find(("suggestion", 0usize)).label(), Some("j_gun"));
        assert!(f32::from(window.find("suggestions").bounds().size.width) >= 180.);
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_24_a_comma_list_is_committed_as_typed_only_when_the_field_takes_lists(cx: &mut TestAppContext) {
    let (window, log, field) = number(cx, 300.);
    focus_number(window, &field, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("enter", cx);
        window.input("1,2,3", cx);
        window.press("enter", cx);
        assert!(field.read(cx).is_typing(), "a plain number field refuses a list");
        window.press("escape", cx);
        field.update(cx, |f, _| f.set_list_paste(true));
        window.press("enter", cx);
        window.input("1,2,3", cx);
        window.press("enter", cx);
        assert!(!field.read(cx).is_typing());
    })
    .expect("window");
    assert_eq!(*log.borrow(), [ScrubEvent::Cancel, ScrubEvent::Commit("1,2,3".into())]);
}

// ── Sizes, marks and buttons (AP-PROP-29, -42, -45, -52, -53, -58, -63, -66) ─────────────────────────

#[gpui_kit::test]
fn ap_prop_45_a_value_changed_under_an_open_number_editor_drops_the_typing(cx: &mut TestAppContext) {
    let (window, _, field) = number(cx, 300.);
    focus_number(window, &field, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("enter", cx);
        window.input("9", cx);
        assert!(field.read(cx).is_typing());
        field.update(cx, |f, cx| f.set_value("7", window, cx));
        assert!(!field.read(cx).is_typing(), "the user was editing something that is no longer there");
        assert_eq!(field.read(cx).value().as_ref(), "7");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_52_53_the_swatch_is_36_px_and_the_picker_232(cx: &mut TestAppContext) {
    let (window, _, swatch) = swatch(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(f32::from(window.find("swatch").bounds().size.width), 36.);
        swatch.read(cx).focus_handle(cx).focus(window, cx);
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(f32::from(window.find("picker").bounds().size.width), 232. + 24., "232 px of content inside a 12 px padding");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_58_browse_hides_below_150_px_and_says_why_it_is_disabled(cx: &mut TestAppContext) {
    let make = |width: f32, browse: Browse, cx: &mut TestAppContext| {
        host::<PathField, PathEvent>(cx, width, move |window, cx| {
            let mut f = PathField::new("Model", "a\\\\b.xmodel_bin", "", window, cx);
            f.set_browse(browse, cx);
            f
        })
    };
    let (window, log, _) = make(300., Browse::Ready("Choose a file in model_export".into()), cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(window.find("browse").label(), Some("Choose a file in model_export"));
        window.click("browse", cx);
    })
    .expect("window");
    assert_eq!(*log.borrow(), [PathEvent::Browse]);
    let (window, _, _) = make(300., Browse::Disabled("Browsing needs the BO3 install. This is mock data.".into()), cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("browse").label(), Some("Browsing needs the BO3 install. This is mock data."));
    })
    .expect("window");
    let (window, _, _) = make(140., Browse::Ready("x".into()), cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("browse").is_none(), "below 150 px there is no Browse");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_63_the_reference_buttons_say_what_they_do_and_hide_below_120_px(cx: &mut TestAppContext) {
    let (window, log, field) = reference(cx, "mdl_01", models());
    cx.update_window(window, |_, window, cx| {
        field.update(cx, |f, cx| f.set_can_follow(true, cx));
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(window.find("all").label(), Some("All xmodel assets (Alt+↓)"));
        assert_eq!(window.find("open").label(), Some("Open mdl_01 (F12, or Ctrl+click the name)"));
        window.click("open", cx);
    })
    .expect("window");
    assert_eq!(*log.borrow(), [RefEvent::Follow("mdl_01".into())]);
    let (narrow, _, field) = host::<RefField, RefEvent>(cx, 100., |window, cx| {
        let source: RefSource = Rc::new(|_, _, _| Task::ready(Vec::new()));
        RefField::new("Model", None, "xmodel", "mdl_01", source, window, cx)
    });
    cx.update_window(narrow, |_, window, cx| {
        field.update(cx, |f, cx| f.set_can_follow(true, cx));
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("all").is_none() && window.try_find("open").is_none(), "both hide below 120 px");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_66_the_reference_list_shows_ten_lines_in_a_card_of_360_to_560_px(cx: &mut TestAppContext) {
    let (window, _, field) = reference(cx, "", models());
    focus_ref(window, &field, cx);
    cx.update_window(window, |_, window, cx| window.press("alt-down", cx)).expect("window");
    settle(window, cx);
    cx.update_window(window, |_, window, cx| {
        let card = window.find("suggestions").bounds();
        assert_eq!(f32::from(card.size.width), 360., "a field narrower than 360 px gets 360");
        assert_eq!(f32::from(window.find(("suggestion", 0usize)).bounds().size.height), 24.);
        assert!(
            window.try_find(("suggestion", 9usize)).is_some() && window.try_find(("suggestion", 11usize)).is_none(),
            "ten lines and the part of the next"
        );
        // The wheel scrolls three lines a notch.
        window.scroll("suggestions", gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -3.)), cx);
        assert!(window.try_find(("suggestion", 0usize)).is_none() && window.try_find(("suggestion", 3usize)).is_some());
    })
    .expect("window");
}

type Clicks = Rc<RefCell<Vec<&'static str>>>;

struct MarkRow {
    problem: Option<&'static str>,
    disabled: Option<&'static str>,
    was: Option<&'static str>,
    parent: bool,
    clicks: Clicks,
}

impl Render for MarkRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (undo, up) = (self.clicks.clone(), self.clicks.clone());
        let mut row = PropertyRow::new("row", "Damage", LabelColumn::fit(100.))
            .problem(self.problem)
            .on_undo(move |_, _| undo.borrow_mut().push("undo"))
            .on_use_parent(move |_, _| up.borrow_mut().push("parent"));
        if let Some(reason) = self.disabled {
            row = row.disabled(reason);
        }
        if let Some(was) = self.was {
            row = row.changed(was);
        }
        if self.parent {
            row = row.parent_value("10");
        }
        div().w(px(600.)).child(row)
    }
}

fn mark_row(cx: &mut TestAppContext, row: impl FnOnce(Clicks) -> MarkRow) -> (AnyWindowHandle, Clicks) {
    let clicks: Clicks = Rc::new(RefCell::new(Vec::new()));
    let made = row(clicks.clone());
    let window = open(cx, move |_, cx| cx.new(|_| made));
    (window, clicks)
}

#[gpui_kit::test]
fn ap_prop_42_the_mark_slot_shows_a_warning_for_a_problem_and_a_ban_for_a_disabled_row(cx: &mut TestAppContext) {
    let blank = |clicks| MarkRow { problem: None, disabled: None, was: None, parent: false, clicks };
    let (window, _) = mark_row(cx, |c| MarkRow { problem: Some("‘x’ is not a number"), disabled: Some("Disabled"), ..blank(c) });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("mark").label(), Some("‘x’ is not a number"), "a problem wins the slot");
    })
    .expect("window");
    let (window, _) = mark_row(cx, |c| MarkRow { disabled: Some("Disabled by the deffile"), ..blank(c) });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("mark").label(), Some("Disabled by the deffile"));
    })
    .expect("window");
    let (window, _) = mark_row(cx, blank);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("mark").is_none(), "no mark when there is nothing to say");
    })
    .expect("window");
}

#[gpui_kit::test]
fn ap_prop_29_undo_shows_on_a_changed_row_and_use_parent_on_an_overriding_one(cx: &mut TestAppContext) {
    let (window, clicks) = mark_row(cx, |clicks| MarkRow { problem: None, disabled: None, was: Some("5"), parent: true, clicks });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("undo").label(), Some("Undo change (was 5)"));
        assert!(window.try_find("use-parent").is_none(), "the parent arrow shows only while the row has not changed this session");
        window.click("undo", cx);
    })
    .expect("window");
    assert_eq!(*clicks.borrow(), ["undo"]);
    let (window, clicks) = mark_row(cx, |clicks| MarkRow { problem: None, disabled: None, was: None, parent: true, clicks });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("undo").is_none());
        assert_eq!(window.find("use-parent").label(), Some("Overrides parent value: 10\nClick to revert to the inherited value."));
        window.click("use-parent", cx);
    })
    .expect("window");
    assert_eq!(*clicks.borrow(), ["parent"]);
}

// ── SpinBox commit on demand (Lidar LGT-045) ────────────────────────────────────────────────────────

#[gpui_kit::test]
fn spin_box_commit_takes_the_typed_text_without_blur_or_enter(cx: &mut TestAppContext) {
    let (window, log, field) = host(cx, 200., |window, cx| SpinBox::new("Desired Faces", window, cx).range(4., 24.).step(1.).decimals(0).value(6.));
    activate(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
    })
    .expect("window");
    cx.run_until_parked();
    assert_eq!(*log.borrow(), [SpinEvent::Focused], "Tab onto the box reports the focus once");
    let value = cx
        .update_window(window, |_, window, cx| {
            window.press("ctrl-a", cx);
            window.input("12", cx);
            assert_eq!(field.read(cx).current(), 6., "typing alone does not commit");
            field.update(cx, |s, cx| s.commit(window, cx))
        })
        .expect("window");
    assert_eq!(value, 12.);
    assert_eq!(*log.borrow(), [SpinEvent::Focused, SpinEvent::Changed(12.)], "focus is reported once, then the committed change");
    cx.update_window(window, |_, window, cx| {
        window.press("ctrl-a", cx);
        window.input("99", cx);
        let v = field.update(cx, |s, cx| s.commit(window, cx));
        assert_eq!(v, 24., "clamped");
        window.press("ctrl-a", cx);
        window.input("abc", cx);
        assert_eq!(field.update(cx, |s, cx| s.commit(window, cx)), 24., "not a number keeps the last value");
    })
    .expect("window");
}

#[gpui_kit::test]
fn spin_box_reports_focus_once_for_a_click_and_again_after_it_left(cx: &mut TestAppContext) {
    let (window, log, _field) = host(cx, 200., |window, cx| SpinBox::new("Desired Faces", window, cx).range(4., 24.).value(6.));
    activate(window, cx);
    cx.update_window(window, |_, window, cx| window.render_frame(cx)).expect("window");
    let click = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| window.click("Desired Faces", cx)).expect("window");
        cx.run_until_parked();
    };
    click(cx);
    assert_eq!(*log.borrow(), [SpinEvent::Focused], "a click on the box reports the focus once");
    click(cx);
    assert_eq!(*log.borrow(), [SpinEvent::Focused], "a second click in the focused box reports nothing");
    cx.update_window(window, |_, window, cx| window.blur(cx)).expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.focus_next(cx)).expect("window");
    cx.run_until_parked();
    assert_eq!(*log.borrow(), [SpinEvent::Focused, SpinEvent::Focused], "Tab back in reports it again");
}
