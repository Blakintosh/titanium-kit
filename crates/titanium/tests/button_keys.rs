//! Titanium's buttons act once per activation (T-041): a click, an Enter or a Space on a focused `Button`, `IconButton`
//! or `SplitButton` action half runs its handler once, a held key once however long it repeats, and a disabled or busy
//! button never. GPUI also clicks a focused element when Enter or Space is released; Titanium acts on the press, so that
//! second click must not reach the handler. An app's own key bindings still come first, and keys a button doesn't use
//! pass on to it.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ClickEvent, Context, InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, KeyUpEvent,
    Keystroke, ParentElement as _, PlatformInput, Render, Styled as _, TestAppContext, Window, div, px, size,
};
use titanium::prelude::*;
use titanium::theme::ThemeId;

gpui_kit::actions!(titanium_button_keys, [Hotkey, Submit]);

/// What ran, in order.
type Log = Rc<RefCell<Vec<&'static str>>>;

fn logs(log: &Log, name: &'static str) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let log = log.clone();
    move |_, _, _| log.borrow_mut().push(name)
}

fn count(log: &Log, name: &str) -> usize {
    log.borrow().iter().filter(|n| **n == name).count()
}

/// A pane of buttons: plain and icon-only, disabled, one that goes busy when pressed, a split button, and one inside a
/// form that submits on Enter through a binding of its own (as a dialog does). The pane catches an app hotkey (F5) and
/// logs any Enter or Space that reaches its own key handler.
struct Host {
    log: Log,
    busy: bool,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = &self.log;
        let (hotkey, submit, pane_keys, menu) = (log.clone(), log.clone(), log.clone(), log.clone());
        let bake = cx.listener(|this: &mut Host, _: &ClickEvent, _, cx| {
            this.log.borrow_mut().push("bake");
            this.busy = true;
            cx.notify();
        });
        let split = SplitButton::new(
            Button::new("split", "Build").on_click(logs(log, "split")),
            "split-modes",
            "Build modes",
            vec![MenuEntry::item("Lighting only", move |_, _| menu.borrow_mut().push("split-menu"))],
        );
        let form = div()
            .id("form")
            .key_context("ButtonKeysForm")
            .on_action(move |_: &Submit, _, _| submit.borrow_mut().push("submit"))
            .child(Button::new("apply", "Apply").on_click(logs(log, "apply")));
        div()
            .id("pane")
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .p(px(16.))
            .on_action(move |_: &Hotkey, _, _| hotkey.borrow_mut().push("hotkey"))
            .on_key_down(move |event, _, _| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    pane_keys.borrow_mut().push("pane-key");
                }
            })
            .child(Button::new("plain", "Rebuild").on_click(logs(log, "plain")))
            .child(IconButton::new("icon", Icon::Close, "Close").on_click(logs(log, "icon")))
            .child(Button::new("off", "Publish").disabled("Nothing to publish").on_click(logs(log, "off")))
            .child(Button::new("bake", "Bake").busy(self.busy).on_click(bake))
            .child(split)
            .child(form)
    }
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Log) {
    cx.update(|cx| {
        titanium::init(ThemeId::Graphite, cx);
        cx.bind_keys([KeyBinding::new("f5", Hotkey, None), KeyBinding::new("enter", Submit, Some("ButtonKeysForm"))]);
    });
    let log: Log = Rc::default();
    let host_log = log.clone();
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(600.), px(500.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |_, cx| cx.new(|_| Host { log: host_log, busy: false }),
        )
        .expect("open test window");
        window
    });
    (window, log)
}

/// Holds `key` down through `repeats` auto-repeats, then lets it go, as a keyboard does.
fn hold(window: &mut Window, key: &'static str, repeats: usize, cx: &mut App) {
    let keystroke = Keystroke::parse(key).expect("keystroke");
    window.render_frame(cx);
    for held in (0..=repeats).map(|i| i > 0) {
        window.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent { keystroke: keystroke.clone(), is_held: held, prefer_character_input: false }),
            cx,
        );
    }
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    window.render_frame(cx);
}

#[gpui_kit::test]
fn a_click_an_enter_and_a_space_each_act_once(cx: &mut TestAppContext) {
    let (window, log) = open(cx);
    cx.update_window(window, |_, window, cx| {
        for id in ["plain", "icon"] {
            window.click(id, cx);
            assert_eq!(count(&log, id), 1, "{id}: a click acts once");
            assert_eq!(window.find(id).focused(), Some(true), "{id}: the click focused it");
            window.within(id).press("enter", cx);
            assert_eq!(count(&log, id), 2, "{id}: Enter acts once");
            window.within(id).press("space", cx);
            assert_eq!(count(&log, id), 3, "{id}: Space acts once");
        }
        assert_eq!(count(&log, "pane-key"), 0, "a key a button used goes no further: {:?}", log.borrow());
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_held_key_acts_once_however_long_it_repeats(cx: &mut TestAppContext) {
    let (window, log) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("plain", cx);
        assert_eq!(count(&log, "plain"), 1, "the click that focuses it");
        hold(window, "enter", 4, cx);
        assert_eq!(count(&log, "plain"), 2, "Enter held through four repeats acts once");
        hold(window, "space", 4, cx);
        assert_eq!(count(&log, "plain"), 3, "Space held through four repeats acts once");
        assert_eq!(window.find("plain").focused(), Some(true), "and the button keeps the keyboard");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_disabled_or_busy_button_doesnt_act(cx: &mut TestAppContext) {
    let (window, log) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("off", cx);
        window.press("enter", cx);
        window.press("space", cx);
        assert_eq!(count(&log, "off"), 0, "a disabled button takes no click and no key: {:?}", log.borrow());

        window.click("bake", cx);
        assert_eq!(count(&log, "bake"), 1, "the press that sets it busy");
        window.click("bake", cx);
        window.press("enter", cx);
        window.press("space", cx);
        assert_eq!(count(&log, "bake"), 1, "a busy button takes no click and no key: {:?}", log.borrow());
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_apps_keys_come_first_and_modified_keys_dont_press(cx: &mut TestAppContext) {
    let (window, log) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("plain", cx);
        window.press("f5", cx);
        assert_eq!(count(&log, "hotkey"), 1, "an app hotkey still runs while a button has the keyboard");
        window.press("ctrl-enter", cx);
        window.press("shift-space", cx);
        assert_eq!(count(&log, "plain"), 1, "F5, Ctrl+Enter and Shift+Space don't press the focused button: {:?}", log.borrow());

        window.click("apply", cx);
        assert_eq!(count(&log, "apply"), 1, "the click that focuses Apply");
        window.within("apply").press("enter", cx);
        assert_eq!(count(&log, "submit"), 1, "the form's Enter binding wins over its focused button");
        assert_eq!(count(&log, "apply"), 1, "and the button doesn't act on the key's release either");
        window.within("apply").press("space", cx);
        assert_eq!(count(&log, "apply"), 2, "Space, which the form doesn't bind, presses it once");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_split_buttons_halves_act_apart(cx: &mut TestAppContext) {
    let (window, log) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.click("split", cx);
        window.within("split").press("enter", cx);
        window.within("split").press("space", cx);
        window.render_frame(cx);
        assert_eq!(count(&log, "split"), 3, "a click, Enter and Space on the action half act once each");
        assert!(window.try_find("popup-menu").is_none(), "and none of them opens the modes menu");

        window.click("split-modes", cx);
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some(), "the caret opens the modes menu");
        assert_eq!(count(&log, "split"), 3, "without running the action");
        assert_eq!(count(&log, "split-menu"), 0, "or a mode");
    })
    .expect("window");
}
