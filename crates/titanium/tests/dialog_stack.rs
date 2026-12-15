//! Which dialog is on top: `overlay::top_dialog` reads the dialog layer's stack, so a caller can close the dialog it
//! opened and never another, wherever focus has gone. Each test drives real dialogs in a headless window: stacked
//! dialogs, focus moved behind a modal or into a lower dialog, a dialog opened again, and closes by button and Escape.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement, MouseButton, Render, SharedString,
    Styled as _, TestAppContext, Window, div, px, size,
};
use titanium::overlay::{DialogId, close_dialog, is_dialog_open, open_dialog, top_dialog};
use titanium::prelude::{DialogSpec, Text, Verb, text};
use titanium::theme::ThemeId;

/// The app behind the dialogs: one focusable surface, to move focus behind a modal.
struct Behind {
    focus: FocusHandle,
}

impl Render for Behind {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

/// A window with Titanium's root (so the dialog layer is there), and the focus handle of what is behind the dialogs.
fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, FocusHandle) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(900.), px(700.)) };
        let (window, behind) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            |_, cx| cx.new(|cx| Behind { focus: cx.focus_handle() }),
        )
        .expect("open test window");
        (window, behind.read(cx).focus.clone())
    })
}

/// Opens a dialog named `name`, its buttons "Apply <name>" (closes it with `close_dialog`) and "Close <name>" (Cancel);
/// `closed` counts its Cancel and Escape closes. Returns the top dialog read straight after the open: this one.
fn open_named(window: &mut Window, cx: &mut App, name: &str, closed: &Rc<Cell<u32>>) -> DialogId {
    let (title, primary, cancel) = (SharedString::from(name.to_owned()), format!("Apply {name}"), SharedString::from(format!("Close {name}")));
    let closed = closed.clone();
    open_dialog(window, cx, move |_, _| {
        let closed = closed.clone();
        DialogSpec::new(title.clone(), text(Text::Body, "Body."), Verb::new(primary.clone()), close_dialog)
            .cancel(cancel.clone())
            .on_close(move |_, _| closed.set(closed.get() + 1))
    });
    top_dialog(window, cx).expect("an open puts its dialog on top")
}

/// Clicks the button `id` whose label is `label`: stacked dialogs each have a `dialog-cancel` and a `dialog-primary`,
/// told apart by their labels.
fn click_labelled(window: &mut Window, id: &'static str, label: &str, cx: &mut App) {
    window.render_frame(cx);
    let button = window.find_all(id).into_iter().find(|b| b.label() == Some(label)).expect("a button with that label in the last frame");
    let at = button.bounds().center();
    window.pointer_move(at, None, cx);
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

#[gpui_kit::test]
fn the_top_dialog_follows_every_open_and_close_of_the_stack(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let closed = Rc::new(Cell::new(0));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(top_dialog(window, cx), None, "no dialog yet");

        let first = open_named(window, cx, "First", &closed);
        assert_eq!(top_dialog(window, cx), Some(first.clone()));
        assert_eq!(first.clone(), first, "a copy names the same dialog");

        let second = open_named(window, cx, "Second", &closed);
        window.render_frame(cx);
        assert_ne!(first, second, "two dialogs, two ids");
        assert_eq!(top_dialog(window, cx), Some(second.clone()));

        // The caller's pattern: close only while its own dialog is the top one. Holding the lower one closes nothing.
        if top_dialog(window, cx) == Some(first.clone()) {
            close_dialog(window, cx);
        }
        assert_eq!(top_dialog(window, cx), Some(second.clone()), "the lower dialog's holder closed nothing");

        close_dialog(window, cx);
        window.render_frame(cx);
        assert_eq!(top_dialog(window, cx), Some(first.clone()), "closing the top leaves the one below on top");
        assert_ne!(top_dialog(window, cx), Some(second), "a closed dialog is never the top again");

        close_dialog(window, cx);
        window.render_frame(cx);
        assert_eq!(top_dialog(window, cx), None);
        assert!(!is_dialog_open(window, cx));
    })
    .expect("window");
    assert_eq!(closed.get(), 0, "close_dialog runs no on_close, as before");
}

#[gpui_kit::test]
fn focus_moved_behind_a_modal_or_into_a_lower_dialog_leaves_the_top_where_it_is(cx: &mut TestAppContext) {
    let (window, behind) = open(cx);
    let closed = Rc::new(Cell::new(0));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let first = open_named(window, cx, "First", &closed);
        // The handle the open focused: what a caller could only guess "top" from before.
        let first_focus = window.focused(cx).expect("an open focuses its dialog");
        window.render_frame(cx);

        window.focus(&behind, cx);
        window.render_frame(cx);
        assert!(behind.is_focused(window), "focus is behind the modal");
        assert!(!first_focus.contains_focused(window, cx), "so focus no longer says the dialog is on top");
        assert_eq!(top_dialog(window, cx), Some(first.clone()), "but the stack does");

        let second = open_named(window, cx, "Second", &closed);
        window.render_frame(cx);
        window.focus(&behind, cx);
        window.render_frame(cx);
        assert_eq!(top_dialog(window, cx), Some(second.clone()), "focus behind both: the second is on top");

        // Focus inside the lower dialog would have passed for "top"; the stack says otherwise.
        window.focus(&first_focus, cx);
        window.render_frame(cx);
        assert!(first_focus.contains_focused(window, cx), "focus is inside the lower dialog");
        assert_eq!(top_dialog(window, cx), Some(second), "the second is still the top");
        assert!(top_dialog(window, cx) != Some(first.clone()), "so a caller holding the first closes nothing");
    })
    .expect("window");
    assert_eq!(closed.get(), 0);
}

#[gpui_kit::test]
fn a_dialog_opened_again_is_another_dialog(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let closed = Rc::new(Cell::new(0));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let before = open_named(window, cx, "Files", &closed);
        close_dialog(window, cx);
        window.render_frame(cx);
        assert_eq!(top_dialog(window, cx), None);

        // The same dialog, opened again from the same code: a new entry, a new id.
        let again = open_named(window, cx, "Files", &closed);
        window.render_frame(cx);
        assert_ne!(before, again, "opened again is another dialog");
        assert_eq!(top_dialog(window, cx), Some(again.clone()));

        // A holder of the earlier one closes nothing now.
        if top_dialog(window, cx) == Some(before.clone()) {
            close_dialog(window, cx);
        }
        assert_eq!(top_dialog(window, cx), Some(again), "the reopened dialog stays up");
        close_dialog(window, cx);
    })
    .expect("window");
}

#[gpui_kit::test]
fn buttons_and_escape_close_the_top_dialog_and_the_one_below_becomes_the_top(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let (first_closed, second_closed, third_closed, fourth_closed) =
        (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let first = open_named(window, cx, "First", &first_closed);
        let second = open_named(window, cx, "Second", &second_closed);

        // Cancel on the top dialog.
        click_labelled(window, "dialog-cancel", "Close Second", cx);
        assert_eq!(top_dialog(window, cx), Some(first.clone()), "Cancel closed the second");
        assert_eq!((first_closed.get(), second_closed.get()), (0, 1), "and ran its on_close only");

        // Escape on the top dialog.
        let third = open_named(window, cx, "Third", &third_closed);
        assert_ne!(third, second, "a later dialog is never an earlier one");
        window.render_frame(cx);
        window.press("escape", cx);
        assert_eq!(top_dialog(window, cx), Some(first.clone()), "Escape closed the third");
        assert_eq!((first_closed.get(), third_closed.get()), (0, 1), "and ran its on_close only");

        // A primary that closes its own dialog (`close_dialog`).
        let fourth = open_named(window, cx, "Fourth", &fourth_closed);
        assert_eq!(top_dialog(window, cx), Some(fourth));
        click_labelled(window, "dialog-primary", "Apply Fourth", cx);
        assert_eq!(top_dialog(window, cx), Some(first.clone()), "the primary closed the fourth");
        assert_eq!(fourth_closed.get(), 0, "a primary runs no on_close, as before");

        // The last one, by its own Cancel.
        click_labelled(window, "dialog-cancel", "Close First", cx);
        assert_eq!(top_dialog(window, cx), None, "Cancel closed the first; the stack is empty");
        assert_eq!(first_closed.get(), 1);
        assert!(!is_dialog_open(window, cx));
    })
    .expect("window");
}
