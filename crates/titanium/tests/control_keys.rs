//! Titanium's check, radio and tool buttons act once per activation (T-042). A click or a Space on a focused `Checkbox`,
//! `Radio` or `ToolButton` (and an Enter on a `ToolButton`) runs its handler once, however long the key is held and
//! whether or not the window draws while it is down. An Enter on a focused `Checkbox` or `Radio` belongs to its parent (a
//! dialog's default button) and never toggles or picks it. GPUI also clicks a focused element when Enter or Space is
//! released; these controls act on the press, so that second click must not reach them. A disabled control never acts,
//! a modified key never presses one, and an app's own key bindings still come first.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, KeyUpEvent, Keystroke,
    ParentElement as _, PlatformInput, Render, StatefulInteractiveElement as _, Styled as _, TestAppContext, Window, div, px, size,
};
use titanium::prelude::*;
use titanium::theme::ThemeId;

gpui_kit::actions!(titanium_control_keys, [Hotkey, Submit]);

/// The controls' state and what ran, in order. The host draws from it, so a frame drawn while a key is down shows each
/// control as its handler left it, as a real window does.
#[derive(Default)]
struct State {
    checked: bool,
    grid: bool,
    chosen: usize,
    /// Every value the `check` checkbox was given.
    checks: Vec<bool>,
    log: Vec<&'static str>,
}

type Shared = Rc<RefCell<State>>;

fn count(state: &Shared, name: &str) -> usize {
    state.borrow().log.iter().filter(|n| **n == name).count()
}

fn checks(state: &Shared) -> Vec<bool> {
    state.borrow().checks.clone()
}

/// A handler that only logs `name`.
fn logs(state: &Shared, name: &'static str) -> impl Fn(&mut Window, &mut App) + 'static {
    let state = state.clone();
    move |_, _| state.borrow_mut().log.push(name)
}

/// A pane of controls: a checkbox that keeps its state, a disabled one, one inside a clickable row and one inside a
/// form that submits on Enter through a binding of its own (as a dialog does); three radios, one of which the app
/// refuses to pick; a tool button, a toggle tool button and a disabled one. The pane catches an app hotkey (F5) and
/// logs any Enter or Space that reaches its own key handler.
struct Host {
    state: Shared,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let state = &self.state;
        let (checked, grid, chosen) = {
            let s = state.borrow();
            (s.checked, s.grid, s.chosen)
        };
        let check = {
            let state = state.clone();
            Checkbox::new("check", "Clear selection on placement", checked).on_toggle(move |on, _, _| {
                let mut s = state.borrow_mut();
                s.checked = on;
                s.checks.push(on);
            })
        };
        let pick_b = {
            let state = state.clone();
            Radio::new("pick-b", "All in use", chosen == 1).on_pick(move |_, _| {
                let mut s = state.borrow_mut();
                s.chosen = 1;
                s.log.push("pick-b");
            })
        };
        let grid_button = {
            let state = state.clone();
            ToolButton::new("grid", "Grid").text_fallback().checked(grid).on_click(move |_, _| {
                let mut s = state.borrow_mut();
                s.grid = !s.grid;
                s.log.push("grid");
            })
        };
        let (hotkey, submit, pane_keys) = (state.clone(), state.clone(), state.clone());
        let off = logs(state, "check-off");
        let nested = logs(state, "row-check");
        let row = logs(state, "row");
        let in_form = logs(state, "form-check");
        div()
            .id("pane")
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .p(px(16.))
            .on_action(move |_: &Hotkey, _, _| hotkey.borrow_mut().log.push("hotkey"))
            .on_key_down(move |event, _, _| match event.keystroke.key.as_str() {
                "enter" => pane_keys.borrow_mut().log.push("pane-enter"),
                "space" => pane_keys.borrow_mut().log.push("pane-space"),
                _ => {}
            })
            .child(check)
            .child(Checkbox::new("check-off", "Locked", false).disabled("Read-only map").on_toggle(move |_, w, cx| off(w, cx)))
            .child(
                div()
                    .id("row")
                    .on_click(move |_, w, cx| row(w, cx))
                    .child(Checkbox::new("row-check", "Show", false).on_toggle(move |_, w, cx| nested(w, cx))),
            )
            .child(
                div()
                    .id("form")
                    .key_context("ControlKeysForm")
                    .on_action(move |_: &Submit, _, _| submit.borrow_mut().log.push("submit"))
                    .child(Checkbox::new("form-check", "Force replacement", false).on_toggle(move |_, w, cx| in_form(w, cx))),
            )
            .child(Radio::new("pick-a", "All", chosen == 0).on_pick(logs(state, "pick-a")))
            .child(pick_b)
            .child(Radio::new("pick-locked", "All in use, top", false).on_pick(logs(state, "pick-locked")))
            .child(ToolButton::new("tool", "Run").text_fallback().on_click(logs(state, "tool")))
            .child(grid_button)
            .child(ToolButton::new("tool-off", "Bake").text_fallback().disabled("Baking").on_click(logs(state, "tool-off")))
    }
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Shared) {
    cx.update(|cx| {
        titanium::init(ThemeId::Graphite, cx);
        cx.bind_keys([KeyBinding::new("f5", Hotkey, None), KeyBinding::new("enter", Submit, Some("ControlKeysForm"))]);
    });
    let state = Shared::default();
    let host_state = state.clone();
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(640.), px(800.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |_, cx| cx.new(|_| Host { state: host_state }),
        )
        .expect("open test window");
        window
    });
    (window, state)
}

/// Presses `key` as a keyboard does: down, `repeats` auto-repeats, then up. The window draws a frame after each key-down,
/// as a real one does while a key is held, so the key-up meets the controls drawn from the state the press left.
/// (`press` sends the down and the up with no frame between them.)
fn stroke(window: &mut Window, key: &'static str, repeats: usize, cx: &mut App) {
    let keystroke = Keystroke::parse(key).expect("keystroke");
    window.render_frame(cx);
    for held in (0..=repeats).map(|i| i > 0) {
        window.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent { keystroke: keystroke.clone(), is_held: held, prefer_character_input: false }),
            cx,
        );
        window.render_frame(cx);
    }
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    window.render_frame(cx);
}

#[gpui_kit::test]
fn a_checkbox_toggles_once_on_space_and_leaves_enter_to_its_parent(cx: &mut TestAppContext) {
    let (window, state) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("check", cx);
        assert_eq!(checks(&state), [true], "a click toggles it once");
        assert_eq!(window.find("check").focused(), Some(true), "and focuses it");
        window.within("check").press("space", cx);
        assert_eq!(checks(&state), [true, false], "Space toggles it once");
        stroke(window, "space", 0, cx);
        assert_eq!(checks(&state), [true, false, true], "Space toggles it once while the window draws with the key down");
        assert!(state.borrow().checked, "and it stays toggled");
        assert_eq!(count(&state, "pane-space"), 0, "a Space it took goes no further");

        window.within("check").press("enter", cx);
        stroke(window, "enter", 0, cx);
        assert_eq!(checks(&state), [true, false, true], "Enter doesn't toggle it, on its press or its release");
        assert_eq!(count(&state, "pane-enter"), 2, "Enter is left to its parent, once per press");

        stroke(window, "space", 4, cx);
        assert_eq!(checks(&state), [true, false, true, false], "Space held through four repeats toggles it once");
        assert_eq!(window.find("check").focused(), Some(true), "and it keeps the keyboard");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_radio_picks_once_on_space_and_never_on_enter(cx: &mut TestAppContext) {
    let (window, state) = open(cx);
    cx.update_window(window, |_, window, cx| {
        // The app refuses this choice, so the radio stays unchosen and keeps asking.
        window.click("pick-locked", cx);
        assert_eq!(count(&state, "pick-locked"), 1, "a click picks it once");
        assert_eq!(window.find("pick-locked").focused(), Some(true), "and focuses it");
        window.within("pick-locked").press("enter", cx);
        stroke(window, "enter", 0, cx);
        assert_eq!(count(&state, "pick-locked"), 1, "Enter doesn't pick it: {:?}", state.borrow().log);
        assert_eq!(count(&state, "pane-enter"), 2, "Enter is left to its parent");
        window.within("pick-locked").press("space", cx);
        assert_eq!(count(&state, "pick-locked"), 2, "Space picks it once");
        stroke(window, "space", 4, cx);
        assert_eq!(count(&state, "pick-locked"), 3, "Space held through four repeats picks it once");

        window.click("pick-b", cx);
        assert_eq!((state.borrow().chosen, count(&state, "pick-b")), (1, 1), "a click picks the choice once");
        window.within("pick-b").press("space", cx);
        window.within("pick-b").press("enter", cx);
        assert_eq!(count(&state, "pick-b"), 1, "the choice already made isn't picked again");
        assert_eq!(count(&state, "pick-a"), 0, "and no other radio acted");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_tool_button_acts_once_per_click_enter_or_space(cx: &mut TestAppContext) {
    let (window, state) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("tool", cx);
        assert_eq!(count(&state, "tool"), 1, "a click acts once");
        assert_eq!(window.find("tool").focused(), Some(true), "and focuses it");
        window.within("tool").press("enter", cx);
        assert_eq!(count(&state, "tool"), 2, "Enter acts once");
        window.within("tool").press("space", cx);
        assert_eq!(count(&state, "tool"), 3, "Space acts once");
        stroke(window, "enter", 4, cx);
        assert_eq!(count(&state, "tool"), 4, "Enter held through four repeats acts once");
        assert_eq!(count(&state, "pane-space"), 0, "a key it took goes no further");

        window.click("grid", cx);
        assert!(state.borrow().grid, "a click turns the toggle on");
        stroke(window, "space", 0, cx);
        assert!(!state.borrow().grid, "Space turns it off and it stays off while the window draws with the key down");
        window.within("grid").press("enter", cx);
        assert!(state.borrow().grid, "Enter turns it back on");
        assert_eq!(count(&state, "grid"), 3, "once each: {:?}", state.borrow().log);
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_disabled_control_doesnt_act(cx: &mut TestAppContext) {
    let (window, state) = open(cx);
    cx.update_window(window, |_, window, cx| {
        for id in ["check-off", "tool-off"] {
            window.click(id, cx);
            window.press("enter", cx);
            window.press("space", cx);
        }
        assert_eq!(count(&state, "check-off") + count(&state, "tool-off"), 0, "no click and no key: {:?}", state.borrow().log);
        assert!(checks(&state).is_empty() && count(&state, "tool") == 0, "and no other control acted");
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_apps_keys_come_first_and_modified_keys_dont_act(cx: &mut TestAppContext) {
    let (window, state) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("check", cx);
        window.press("f5", cx);
        assert_eq!(count(&state, "hotkey"), 1, "an app hotkey still runs while a checkbox has the keyboard");
        window.within("check").press("ctrl-enter", cx);
        window.within("check").press("shift-space", cx);
        assert_eq!(checks(&state), [true], "F5, Ctrl+Enter and Shift+Space don't toggle it");

        window.click("tool", cx);
        window.within("tool").press("ctrl-enter", cx);
        window.within("tool").press("shift-space", cx);
        assert_eq!(count(&state, "tool"), 1, "Ctrl+Enter and Shift+Space don't press a tool button");

        window.click("form-check", cx);
        assert_eq!(count(&state, "form-check"), 1, "the click that focuses it");
        window.within("form-check").press("enter", cx);
        assert_eq!(count(&state, "submit"), 1, "the form's Enter binding runs");
        assert_eq!(count(&state, "form-check"), 1, "and the checkbox doesn't toggle on the key's release either");
        window.within("form-check").press("space", cx);
        assert_eq!(count(&state, "form-check"), 2, "Space, which the form doesn't bind, toggles it once");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_checkbox_in_a_clickable_row_keeps_its_keys(cx: &mut TestAppContext) {
    let (window, state) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("row-check", cx);
        assert_eq!(count(&state, "row-check"), 1, "a click toggles it once");
        // Whether the pointer's click also reaches the row is the row's business; only the keys are checked here.
        let rows = count(&state, "row");
        window.within("row-check").press("space", cx);
        assert_eq!(count(&state, "row-check"), 2, "Space toggles it once");
        window.within("row-check").press("enter", cx);
        assert_eq!(count(&state, "row-check"), 2, "Enter doesn't toggle it");
        assert_eq!(count(&state, "row"), rows, "and neither key clicks the row around it");
        assert_eq!(count(&state, "pane-enter"), 1, "Enter goes on to the pane");
    })
    .expect("window");
}
