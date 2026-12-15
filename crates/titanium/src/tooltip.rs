//! Titanium's tooltips: base's unstyled `Tooltip` surface drawn from Titanium's palette, built through [`view`] so Chase
//! can read the text that is up. Showing, delay and placement stay with GPUI's `.tooltip(..)` and the window's overlay.
//!
//! GPUI builds a tooltip's view once, from the builder of the frame the pointer last moved in, and keeps it while the
//! pointer stays. A control whose tip can change under a resting pointer (Pause becoming Resume, a progress line) builds
//! through [`live`] instead: the tip reads its text from the control's element state each time it draws, so a tip that
//! is up, or one already waiting to show, says what the control says now. Nothing about the control itself changes.
//!
//! With the `test-support` feature the view is wrapped in one that tells `chase::hints` the text while it is drawn and when it goes (`expect tooltip "…"`).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{AnyView, App, AppContext as _, Context, ElementId, IntoElement, ParentElement as _, Render, SharedString, Styled, Window, div, px};

use crate::elevation::{Elevate as _, Elevation};
use crate::theme::Theme;
use crate::tokens::{Space, Text, Width};

/// A text tooltip, for `.tooltip(move |window, cx| tooltip::view(text.clone(), window, cx))`. The text is fixed once
/// the tip shows; a control whose tip changes while it is hovered uses [`live`].
pub(crate) fn view(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> AnyView {
    show(TipText::new(text.into()), window, cx)
}

/// A tooltip builder whose tip follows `text` from frame to frame, for `.tooltip(tooltip::live(&id, text, window))`.
/// Call it from the control's render with the control's own `id`, every frame it has a tip. The text is kept in that
/// element's state, so a tip that is up, or one a pointer move scheduled from an older frame, draws the newest text.
/// The cost is one element-state lookup per frame; nothing is rebuilt or remounted, so the control keeps its id, focus
/// and menus.
pub(crate) fn live(key: &ElementId, text: SharedString, window: &mut Window) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = TipText::kept(key, text, window);
    move |window, cx| show(text.clone(), window, cx)
}

fn show(text: TipText, _: &mut Window, cx: &mut App) -> AnyView {
    let inner: AnyView = cx.new(|_| Tip(text.clone())).into();
    #[cfg(feature = "test-support")]
    {
        cx.new(|_| tracked::Tracked { token: chase::hints::next_token(), text, inner }).into()
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = text;
        inner
    }
}

/// The text a tip draws. A fixed tip owns its own; a live one shares the control's, which the control's render updates.
#[derive(Clone)]
struct TipText(Rc<RefCell<SharedString>>);

impl TipText {
    fn new(text: SharedString) -> Self {
        TipText(Rc::new(RefCell::new(text)))
    }

    /// The text kept for the control `key` (under the element path being drawn), set to `text`. The same cell comes
    /// back every frame the control is drawn with a tip; a frame without one lets GPUI drop it with the tip.
    fn kept(key: &ElementId, text: SharedString, window: &mut Window) -> Self {
        window.with_global_id(key.clone(), |id, window| {
            window.with_element_state::<TipText, _>(id, |kept, _| {
                let kept = match kept {
                    Some(kept) => {
                        if *kept.0.borrow() != text {
                            *kept.0.borrow_mut() = text;
                        }
                        kept
                    }
                    None => TipText::new(text),
                };
                (kept.clone(), kept)
            })
        })
    }

    fn get(&self) -> SharedString {
        self.0.borrow().clone()
    }
}

/// The tip itself: base's unstyled `Tooltip` surface on the popover plane, compact, in the caption face.
struct Tip(TipText);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.0.get();
        #[cfg(test)]
        drawn::note(&text);
        // The margin keeps the tip clear of the pointer; the child carries the surface.
        div().child(surface(gpui_kit::base::Tooltip::new("tooltip-popup"), cx).m_3().child(div().child(text)))
    }
}

/// Dresses `tip` as a tooltip: the popover plane (overlay fill, rim, 6 px radius, shadow), caption text, padded so the
/// one line sits clear of the corners. Shared with the gallery, which draws a tip at rest.
pub(crate) fn surface<E: Styled>(tip: E, cx: &App) -> E {
    let p = Theme::get(cx).palette;
    let (size, line, _, face) = Text::Caption.metrics();
    tip.flex()
        .items_center()
        .justify_between()
        .elevated(Elevation::Popover, cx)
        .text_color(Theme::hsla(p.fg))
        .font_family(face.family())
        .text_size(size)
        .line_height(line)
        .max_w(px(Width::Picker430.px()))
        .py(Space::S1.px())
        .px(Space::S2.px())
        .gap(Space::S3.px())
}

/// A tooltip drawn in place, for the gallery.
pub(crate) fn preview(text: impl Into<SharedString>, cx: &App) -> gpui_kit::Div {
    surface(div(), cx).child(text.into())
}

#[cfg(feature = "test-support")]
mod tracked {
    use gpui_kit::{AnyView, Context, IntoElement, Render, Window};

    pub(super) struct Tracked {
        pub token: u64,
        pub text: super::TipText,
        pub inner: AnyView,
    }

    impl Render for Tracked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            chase::hints::tooltip_shown(self.token, &self.text.get());
            self.inner.clone()
        }
    }

    impl Drop for Tracked {
        fn drop(&mut self) {
            chase::hints::tooltip_gone(self.token);
        }
    }
}

/// The text the last tip drew on this thread, so tests can tell what is up: a tip's view only draws while it shows.
#[cfg(test)]
pub(crate) mod drawn {
    use std::cell::RefCell;

    use gpui_kit::SharedString;

    thread_local! {
        static LAST: RefCell<Option<SharedString>> = const { RefCell::new(None) };
    }

    pub(super) fn note(text: &SharedString) {
        LAST.with(|l| *l.borrow_mut() = Some(text.clone()));
    }

    /// The text drawn since the last call, if a tip drew.
    pub(crate) fn take() -> Option<SharedString> {
        LAST.with(|l| l.borrow_mut().take())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        App, AppContext as _, Context, InputEvent as _, IntoElement, MouseMoveEvent, ParentElement as _, Render, Styled as _, TestAppContext,
        Window, WindowHandle, div, px,
    };

    use super::drawn;
    use crate::button::{Button, IconButton};
    use crate::icon::Icon;
    use crate::menu::{MenuEntry, SplitButton};
    use crate::tokens::Width;

    /// A bake button like Lidar's bolt: the face, its tip and the caret's tip change together; `tip` alone changes
    /// while a job reports progress. The lock's tip changes with each click.
    struct Bolt {
        label: &'static str,
        tip: String,
        menu: &'static str,
        clicks: usize,
    }

    impl Render for Bolt {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let main = Button::new("bolt", self.label).width(Width::Column96).tooltip(self.tip.clone()).on_click(cx.listener(
                |bolt: &mut Bolt, _, _, cx| {
                    bolt.clicks += 1;
                    cx.notify();
                },
            ));
            let lock = IconButton::new("lock", Icon::Lock, "Lock exposure").tooltip(if self.clicks.is_multiple_of(2) { "Lock" } else { "Unlock" });
            div()
                .p(px(40.))
                .flex()
                .gap(px(8.))
                .child(SplitButton::new(main, "bolt-menu", self.menu, vec![MenuEntry::item("Cancel", |_, _| {})]))
                .child(lock)
        }
    }

    fn open(cx: &mut TestAppContext) -> WindowHandle<Bolt> {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|_, _| Bolt { label: "Bake", tip: "Bake lighting".into(), menu: "More lighting builds", clicks: 0 });
        on(window, cx, |window, cx| window.render_frame(cx));
        window
    }

    /// Runs `f` on the window without holding the root view, so it can draw.
    fn on<R>(window: WindowHandle<Bolt>, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        cx.update_window(window.into(), |_, window, cx| f(window, cx)).expect("window")
    }

    /// Changes the bolt as its owner would, without drawing.
    fn set(window: WindowHandle<Bolt>, cx: &mut TestAppContext, f: impl FnOnce(&mut Bolt)) {
        window
            .update(cx, |bolt, _, cx| {
                f(bolt);
                cx.notify();
            })
            .expect("window");
    }

    /// Draws and says which tip is up. GPUI lays a tip out before it checks the tip should still show, so the first
    /// frame settles that and the second is the one read (Chase also waits two frames).
    fn frame(window: WindowHandle<Bolt>, cx: &mut TestAppContext) -> Option<String> {
        on(window, cx, |window, cx| {
            window.render_frame(cx);
            drawn::take();
            window.render_frame(cx);
            drawn::take().map(|t| t.to_string())
        })
    }

    /// Lets the show delay pass, then says which tip is up.
    fn after_delay(window: WindowHandle<Bolt>, cx: &mut TestAppContext) -> Option<String> {
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        frame(window, cx)
    }

    fn pause(bolt: &mut Bolt) {
        (bolt.label, bolt.tip, bolt.menu) = ("Pause", "Pause lighting bake".into(), "Lighting bake controls");
    }

    fn resume(bolt: &mut Bolt) {
        (bolt.label, bolt.tip) = ("Resume", "Resume lighting bake".into());
    }

    #[gpui_kit::test]
    fn a_tip_that_is_up_follows_the_button_when_its_face_or_progress_changes(cx: &mut TestAppContext) {
        let window = open(cx);
        set(window, cx, pause);
        on(window, cx, |window, cx| window.hover("bolt", cx));
        assert_eq!(after_delay(window, cx).as_deref(), Some("Pause lighting bake"));

        set(window, cx, |b| b.tip = "Pause lighting bake. Probes 3 of 8".into());
        assert_eq!(frame(window, cx).as_deref(), Some("Pause lighting bake. Probes 3 of 8"), "progress alone refreshes the tip");

        set(window, cx, resume);
        assert_eq!(frame(window, cx).as_deref(), Some("Resume lighting bake"), "the old face's tip doesn't stay over the new face");
        on(window, cx, |window, _| assert_eq!(window.find("bolt").label(), Some("Resume"), "the same element, renamed"));

        set(window, cx, |_| {});
        assert_eq!(frame(window, cx).as_deref(), Some("Resume lighting bake"), "a redraw with the same tip keeps it up");
    }

    #[gpui_kit::test]
    fn a_show_scheduled_from_the_old_frame_draws_the_new_text(cx: &mut TestAppContext) {
        let window = open(cx);
        set(window, cx, pause);
        frame(window, cx);
        // Schedule a tip on Pause, then change the action without moving the pointer during the show delay.
        let at = on(window, cx, |window, _| window.find("bolt").bounds().center());
        on(window, cx, |window, cx| {
            let modifiers = window.modifiers();
            window.dispatch_event(MouseMoveEvent { position: at, pressed_button: None, modifiers }.to_platform_input(), cx);
        });
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(200));
        set(window, cx, resume);
        assert_eq!(frame(window, cx), None, "nothing shows before the delay");
        assert_eq!(after_delay(window, cx).as_deref(), Some("Resume lighting bake"));
    }

    #[gpui_kit::test]
    fn the_caret_and_icon_buttons_follow_too(cx: &mut TestAppContext) {
        let window = open(cx);
        on(window, cx, |window, cx| window.hover("bolt-menu", cx));
        assert_eq!(after_delay(window, cx).as_deref(), Some("More lighting builds"));
        set(window, cx, pause);
        assert_eq!(frame(window, cx).as_deref(), Some("Lighting bake controls"), "the caret's tip names the running job's menu");

        on(window, cx, |window, cx| window.hover("lock", cx));
        assert_eq!(after_delay(window, cx).as_deref(), Some("Lock"));
        set(window, cx, |b| b.clicks += 1);
        assert_eq!(frame(window, cx).as_deref(), Some("Unlock"));
    }

    #[gpui_kit::test]
    fn a_click_and_the_keyboard_keep_the_button_focused_and_its_tip_current(cx: &mut TestAppContext) {
        let window = open(cx);
        set(window, cx, pause);
        // A click focuses the button. Its pointer move had already scheduled a show with the Pause frame's builder,
        // which a mouse down doesn't cancel, so the tip shows after the click.
        on(window, cx, |window, cx| window.click("bolt", cx));
        let before = on(window, cx, |window, cx| window.focused(cx)).expect("the click focuses the button");
        set(window, cx, resume);
        assert_eq!(after_delay(window, cx).as_deref(), Some("Resume lighting bake"), "the show after the click draws the new face's tip");
        on(window, cx, |window, cx| window.press("enter", cx));
        // At least the click and Enter (how many clicks one Enter makes is the button's business, not this test's).
        assert!(window.update(cx, |bolt, _, _| bolt.clicks).expect("window") >= 2, "Enter reached the focused button");
        assert_eq!(on(window, cx, |window, cx| window.focused(cx)), Some(before), "changing the face kept the focus");
        assert_eq!(frame(window, cx), None, "a key press hides the tip");
    }
}
