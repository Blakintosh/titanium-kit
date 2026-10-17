//! Titanium's tooltips: Kit's `Tooltip` view, built through [`view`] so Chase can read the text that is up.
//!
//! Without the `test-support` feature this is exactly `Tooltip::new(text).build(window, cx)`. With it, the view is
//! wrapped in one that tells `chase::hints` the text while it is drawn and when it goes (`expect tooltip "…"`).

use gpui_kit::{AnyView, App, SharedString, Window};
#[cfg(feature = "test-support")]
use gpui_kit::AppContext as _;

/// A text tooltip, for `.tooltip(move |window, cx| tooltip::view(text.clone(), window, cx))`.
pub(crate) fn view(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> AnyView {
    let text: SharedString = text.into();
    let inner = gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx);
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
