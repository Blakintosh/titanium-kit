//! Titanium's tooltips: base's unstyled `Tooltip` surface drawn from Titanium's palette, built through [`view`] so Chase
//! can read the text that is up. Showing, delay and placement stay with GPUI's `.tooltip(..)` and the window's overlay.
//!
//! With the `test-support` feature the view is wrapped in one that tells `chase::hints` the text while it is drawn and when it goes (`expect tooltip "…"`).

use gpui_kit::{AnyView, App, AppContext as _, Context, IntoElement, ParentElement as _, Render, SharedString, Styled, Window, div, px};

use crate::elevation::{Elevate as _, Elevation};
use crate::theme::Theme;
use crate::tokens::{Space, Text, Width};

/// A text tooltip, for `.tooltip(move |window, cx| tooltip::view(text.clone(), window, cx))`.
pub(crate) fn view(text: impl Into<SharedString>, _: &mut Window, cx: &mut App) -> AnyView {
    let text: SharedString = text.into();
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

/// The tip itself: base's unstyled `Tooltip` surface on the popover plane, compact, in the caption face.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The margin keeps the tip clear of the pointer; the child carries the surface.
        div().child(surface(gpui_kit::base::Tooltip::new("tooltip-popup"), cx).m_3().child(div().child(self.0.clone())))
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
    use gpui_kit::{AnyView, Context, IntoElement, Render, SharedString, Window};

    pub(super) struct Tracked {
        pub token: u64,
        pub text: SharedString,
        pub inner: AnyView,
    }

    impl Render for Tracked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            chase::hints::tooltip_shown(self.token, &self.text);
            self.inner.clone()
        }
    }

    impl Drop for Tracked {
        fn drop(&mut self) {
            chase::hints::tooltip_gone(self.token);
        }
    }
}
