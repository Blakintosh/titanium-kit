//! The app mark: the logo in the title bar, tool windows and empty states. Each app sets its own art once at start
//! (`set_app_mark`, or `set_app_mark_themed` for art drawn for dark and light themes); until then, and in stories, the
//! bird glyph stands in.

use std::sync::Arc;

use gpui_kit::{AnyElement, App, Global, Image, ImageFormat, IntoElement, ParentElement, Styled, div, img, px};

use crate::icon::Icon;
use crate::theme::Theme;

/// Where a mark is drawn, which picks the PNG drawn there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkSize {
    /// 20 px: title bars.
    Small,
    /// 52 px: empty states.
    Large,
}

/// The art of the mark for one theme (`set_app_mark_themed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkArt {
    /// Two PNGs: `small` for marks up to 24 px (a 32 px PNG keeps a 16 px mark sharp at 200% scale), `large` for
    /// anything bigger.
    Png { small: &'static [u8], large: &'static [u8] },
    /// One SVG for every size. GPUI rasterises it once, at twice the size its `width` and `height` give, so give it
    /// about the largest size it is drawn at.
    Svg(&'static [u8]),
}

/// The images of one theme's mark.
#[derive(Clone)]
struct Art {
    small: Arc<Image>,
    large: Arc<Image>,
}

impl Art {
    fn new(art: MarkArt) -> Self {
        let image = |format, bytes: &'static [u8]| Arc::new(Image::from_bytes(format, bytes.to_vec()));
        match art {
            MarkArt::Png { small, large } => Art { small: image(ImageFormat::Png, small), large: image(ImageFormat::Png, large) },
            MarkArt::Svg(svg) => {
                let one = image(ImageFormat::Svg, svg);
                Art { small: one.clone(), large: one }
            }
        }
    }

    /// The image drawn at `side` px.
    fn at(&self, side: f32) -> Arc<Image> {
        if side <= SMALL_UP_TO { self.small.clone() } else { self.large.clone() }
    }
}

/// The largest side the small image is drawn at.
const SMALL_UP_TO: f32 = 24.;

struct AppMark {
    dark: Art,
    light: Art,
}

impl Global for AppMark {}

/// Whether the app has set its mark (`set_app_mark` or `set_app_mark_themed`); until then [`mark`] draws the bird
/// glyph.
pub fn has_app_mark(cx: &App) -> bool {
    cx.has_global::<AppMark>()
}

/// The app's logo: `small` is drawn at 16 px (a 32 px PNG keeps it sharp at 200% scale), `large` at 52 px. The same
/// art in every theme.
pub fn set_app_mark(small: &'static [u8], large: &'static [u8], cx: &mut App) {
    let art = Art::new(MarkArt::Png { small, large });
    cx.set_global(AppMark { dark: art.clone(), light: art });
}

/// The app's logo drawn for each kind of theme: `dark` in graphite, slate, midnight and treyarch, `light` in light.
/// The mark follows the theme as it changes; nothing needs setting again.
pub fn set_app_mark_themed(dark: MarkArt, light: MarkArt, cx: &mut App) {
    cx.set_global(AppMark { dark: Art::new(dark), light: Art::new(light) });
}

/// The active theme's image at `side` px, once the app has set its mark.
fn themed(side: f32, cx: &App) -> Option<Arc<Image>> {
    let m = cx.try_global::<AppMark>()?;
    let art = if Theme::get(cx).id.is_dark() { &m.dark } else { &m.light };
    Some(art.at(side))
}

/// The app's mark as an element: the app's own art once `set_app_mark` has run (20 px for [`MarkSize::Small`], 52 px
/// for [`MarkSize::Large`]), the bird glyph before. For a splash, an About box or a tool window's own title.
///
/// # Use when
/// The app's identity appears in a window the kit does not draw (a splash, About).
/// # Don't use when
/// Inside the kit's title bar and tool windows, which draw it themselves.
pub fn mark(size: MarkSize, cx: &App) -> AnyElement {
    let side = match size {
        MarkSize::Small => 20.,
        MarkSize::Large => 52.,
    };
    match themed(side, cx) {
        Some(image) => img(image).flex_none().size(px(side)).into_any_element(),
        None => {
            let glyph = if size == MarkSize::Small { Icon::Logo.small() } else { Icon::Logo.large() };
            div().flex_none().child(glyph).into_any_element()
        }
    }
}

/// The app's mark at `side` px and `opacity` (0 to 1): a quiet emblem behind a start screen, a large mark on an empty
/// state. The active theme's art, or the bird glyph in the text colour before the app has set its mark.
///
/// # Use when
/// The mark is drawn at a size the fixed [`MarkSize`]s don't give, or faded into the surface behind it (an engraved
/// emblem on a start screen).
/// # Don't use when
/// A title bar, splash or About box: [`mark`] gives the sizes those use.
/// # Example
/// ```ignore
/// titanium::app::app_mark_at(160., 0.06, cx)
/// ```
pub fn mark_at(side: f32, opacity: f32, cx: &App) -> AnyElement {
    let side = side.max(0.);
    let opacity = opacity.clamp(0., 1.);
    match themed(side, cx) {
        Some(image) => img(image).flex_none().size(px(side)).opacity(opacity).into_any_element(),
        None => div().flex_none().opacity(opacity).child(Icon::Logo.view().size(px(side))).into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_image_draws_up_to_24_px() {
        let art = Art::new(MarkArt::Png { small: b"small", large: b"large" });
        assert!(Arc::ptr_eq(&art.at(20.), &art.small));
        assert!(Arc::ptr_eq(&art.at(24.), &art.small));
        assert!(Arc::ptr_eq(&art.at(52.), &art.large));
    }

    #[test]
    fn an_svg_draws_at_every_size() {
        let art = Art::new(MarkArt::Svg(b"<svg/>"));
        assert!(Arc::ptr_eq(&art.at(16.), &art.at(160.)));
        assert_eq!(art.at(16.).format(), ImageFormat::Svg);
    }
}
