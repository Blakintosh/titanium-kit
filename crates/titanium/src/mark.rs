//! The app mark: the logo in the title bar, tool windows and empty states. Each app sets its own PNGs once at start
//! (`set_app_mark`); until then, and in stories, the bird glyph stands in.

use std::sync::Arc;

use gpui_kit::{AnyElement, App, Global, Image, ImageFormat, IntoElement, ParentElement, Styled, div, img, px};

use crate::icon::Icon;

/// Where a mark is drawn, which picks the PNG drawn there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkSize {
    /// 20 px: title bars.
    Small,
    /// 52 px: empty states.
    Large,
}

struct AppMark {
    small: Arc<Image>,
    large: Arc<Image>,
}

impl Global for AppMark {}

/// Whether the app has set its mark (`set_app_mark`); until then [`mark`] draws the bird glyph.
pub fn has_app_mark(cx: &App) -> bool {
    cx.has_global::<AppMark>()
}

/// The app's logo: `small` is drawn at 16 px (a 32 px PNG keeps it sharp at 200% scale), `large` at 52 px.
pub fn set_app_mark(small: &'static [u8], large: &'static [u8], cx: &mut App) {
    let png = |bytes: &'static [u8]| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    cx.set_global(AppMark { small: png(small), large: png(large) });
}

/// The app's mark as an element: the app's own PNG once `set_app_mark` has run (20 px for [`MarkSize::Small`], 52 px
/// for [`MarkSize::Large`]), the bird glyph before. For a splash, an About box or a tool window's own title.
///
/// # Use when
/// The app's identity appears in a window the kit does not draw (a splash, About).
/// # Don't use when
/// Inside the kit's title bar and tool windows, which draw it themselves.
pub fn mark(size: MarkSize, cx: &App) -> AnyElement {
    let side = match size {
        MarkSize::Small => px(20.),
        MarkSize::Large => px(52.),
    };
    match cx.try_global::<AppMark>() {
        Some(m) => {
            let image = if size == MarkSize::Small { m.small.clone() } else { m.large.clone() };
            img(image).flex_none().size(side).into_any_element()
        }
        None => {
            let glyph = if size == MarkSize::Small { Icon::Logo.small() } else { Icon::Logo.large() };
            div().flex_none().child(glyph).into_any_element()
        }
    }
}
