//! `BannerHost` (T-040): a floating banner takes the pointer over its own surface, so a press or a wheel turn on its words,
//! padding or edge never reaches the pane under it, while its own dismiss button still takes its click and its keys. The
//! host's transparent strip beside and between the banners passes presses through to the pane.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, ScrollDelta, Styled as _,
    TestAppContext, TestSupportExt as _, Window, div, point, px, size,
};
use titanium::prelude::*;
use titanium::shell::BannerHost;
use titanium::theme::ThemeId;

/// A pane that counts the presses and wheel turns that reach it, under two banners with a dismiss button each.
struct Host {
    presses: Rc<Cell<usize>>,
    wheels: Rc<Cell<usize>>,
    dismissed: Rc<RefCell<Vec<usize>>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (presses, wheels) = (self.presses.clone(), self.wheels.clone());
        let pane = div()
            .id("pane")
            .test_support()
            .flex_1()
            .w_full()
            .on_mouse_down(MouseButton::Left, move |_, _, _| presses.set(presses.get() + 1))
            .on_scroll(move |_, _, _| wheels.set(wheels.get() + 1));
        let banners = (0..2usize)
            .map(|i| {
                let dismissed = self.dismissed.clone();
                let dismiss = IconButton::new(("dismiss", i), Icon::Close, format!("Dismiss: State {i} export failed"))
                    .on_click(move |_, _, _| dismissed.borrow_mut().push(i));
                Banner::new(("banner", i), Intent::Danger, Icon::Error, format!("State {i} export failed"))
                    .message("The .led changed on disk since the bake began, so it was left untouched. See Output.")
                    .trailing(dismiss)
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        div().size_full().flex().flex_col().child(BannerHost::new(pane).banners(banners))
    }
}

#[gpui_kit::test]
fn a_floating_banner_keeps_presses_on_it_from_the_pane_under_it(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let (presses, wheels, dismissed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let (p, w, d) = (presses.clone(), wheels.clone(), dismissed.clone());
    let window = cx.update(|cx| {
        // Wider than the banners' 760 px, so there is open strip either side of them.
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(1000.), px(400.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |_, cx| cx.new(|_| Host { presses: p, wheels: w, dismissed: d }),
        )
        .expect("open test window");
        window
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let pane = window.find("pane").bounds();
        let (a, b) = (window.find(("banner", 0usize)).bounds(), window.find(("banner", 1usize)).bounds());
        // The layout the presses below rely on: both banners over the pane's foot, open strip beside them and a gap
        // between them.
        let over_pane = pane.contains(&a.origin) && b.bottom() <= pane.bottom() && b.right() <= pane.right();
        assert!(over_pane, "the banners float over the pane: {a:?} {b:?} in {pane:?}");
        assert!(a.left() - pane.left() > px(40.), "open strip left of the banners: {a:?} in {pane:?}");
        assert!(b.top() - a.bottom() >= px(4.), "a gap between the banners: {a:?} {b:?}");
        let in_pane = |at: gpui_kit::Point<gpui_kit::Pixels>| at - pane.origin;

        // On the banner: its words, its padding left of the icon, its right edge, and the second banner's words.
        let (mid_a, mid_b) = (a.size.height / 2., b.size.height / 2.);
        window.click_at(("banner", 0usize), point(px(60.), mid_a), cx);
        assert_eq!(presses.get(), 0, "a press on the banner's words stays on the banner");
        window.click_at(("banner", 0usize), point(px(4.), mid_a), cx);
        window.click_at(("banner", 0usize), point(px(2.), px(2.)), cx);
        assert_eq!(presses.get(), 0, "a press in the banner's padding or on its edge stays on the banner");
        window.click_at(("banner", 0usize), point(a.size.width - px(3.), mid_a), cx);
        window.click_at(("banner", 1usize), point(px(60.), mid_b), cx);
        assert_eq!(presses.get(), 0, "nor at the right edge, nor on the other banner");

        // Its own button still takes the click, and only the button does.
        window.click(("dismiss", 0usize), cx);
        assert_eq!(*dismissed.borrow(), [0], "the dismiss button still takes its click");
        assert_eq!(presses.get(), 0, "a press on Dismiss doesn't also reach the pane");

        // Each activation on the focused button should reach that button once.
        assert_eq!(window.find(("dismiss", 0usize)).focused(), Some(true), "the click focused Dismiss");
        let before = dismissed.borrow().len();
        window.within(("dismiss", 0usize)).press("enter", cx);
        let after_enter = dismissed.borrow().len();
        assert_eq!(after_enter, before + 1, "Enter dismisses once");
        window.within(("dismiss", 0usize)).press("space", cx);
        assert_eq!(dismissed.borrow().len(), after_enter + 1, "Space dismisses once");
        assert!(dismissed.borrow().iter().all(|&i| i == 0), "only the focused banner's button ran: {:?}", dismissed.borrow());
        assert_eq!(presses.get(), 0, "and the keys reach nothing in the pane");

        // A wheel turn over the banner stays there; over open pane it still scrolls the pane.
        window.scroll(("banner", 0usize), ScrollDelta::Lines(point(0., -3.)), cx);
        assert_eq!(wheels.get(), 0, "a wheel turn over the banner doesn't reach the pane");
        window.scroll("pane", ScrollDelta::Lines(point(0., -3.)), cx);
        assert_eq!(wheels.get(), 1, "a wheel turn over open pane does");

        // The transparent strip beside the banners and the gap between them pass presses through.
        window.click_at("pane", in_pane(point(a.left() - px(20.), a.center().y)), cx);
        assert_eq!(presses.get(), 1, "a press beside a banner reaches the pane");
        window.click_at("pane", in_pane(point(a.center().x, a.bottom() + (b.top() - a.bottom()) / 2.)), cx);
        assert_eq!(presses.get(), 2, "a press between the banners reaches the pane");
        window.click_at("pane", in_pane(point(a.center().x, a.top() - px(20.))), cx);
        assert_eq!(presses.get(), 3, "a press above the banners reaches the pane");
    })
    .expect("window");
}
