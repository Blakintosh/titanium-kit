//! Tool windows open where they are told to; the splash is borderless.
#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason

mod common;

use gpui_kit::{AppContext as _, Context, IntoElement, Render, TestAppContext, Window, div};
use titanium::overlay::{open_splash_window, open_tool_window_at, origin_of};
use titanium::theme::ThemeId;

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn a_tool_window_opens_at_its_origin_and_reports_it(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let window = common::opened(cx, |cx| open_tool_window_at("Layers", (320., 240.), (200., 150.), Some((120., 80.)), cx, |_, cx| cx.new(|_| Empty))).0;
    cx.update_window(window, |_, window, _| {
        let bounds = window.bounds();
        assert_eq!(origin_of(window), (120., 80.), "{bounds:?}");
        assert_eq!((f32::from(bounds.size.width), f32::from(bounds.size.height)), (320., 240.));
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_splash_window_opens_at_its_size(cx: &mut TestAppContext) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let window = common::opened(cx, |cx| open_splash_window((480., 270.), cx, |_, cx| cx.new(|_| Empty))).0;
    cx.update_window(window, |_, window, _| {
        let bounds = window.bounds();
        assert_eq!((f32::from(bounds.size.width), f32::from(bounds.size.height)), (480., 270.));
    })
    .expect("window");
}
