//! Titanium's tooltips: base's unstyled `Tooltip` surface drawn from Titanium's palette, built through [`view`] so Chase
//! can read the text that is up. Showing, delay and placement stay with GPUI's `.tooltip(..)` and the window's overlay.
//!
//! With the `test-support` feature the view is wrapped in one that tells `chase::hints` the text while it is drawn and when it goes (`expect tooltip "…"`).

use gpui_kit::{AnyView, App, AppContext as _, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div};

use crate::theme::Theme;
use crate::tokens::{Radius, Text};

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

/// The tip itself: base's unstyled `Tooltip` surface in the overlay colour, one hairline edge, the body face.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        // The margin keeps the tip clear of the pointer; the child carries the surface.
        div().child(
            gpui_kit::base::Tooltip::new("tooltip-popup")
                .flex()
                .items_center()
                .justify_between()
                .font_family(Text::Body.family())
                .m_3()
                .bg(Theme::hsla(p.overlay))
                .text_color(Theme::hsla(p.fg))
                .border_1()
                .border_color(Theme::hsla(p.border))
                .shadow_md()
                .rounded(Radius::Md.px())
                .py_0p5()
                .px_2()
                .text_sm()
                .gap_3()
                .child(div().child(self.0.clone())),
        )
    }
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
