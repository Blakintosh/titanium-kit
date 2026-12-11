//! The app's asset source: Titanium's own icons (drawn for its 16 px grid, see `icon.rs`) over the bundled icon set.

use std::borrow::Cow;

use gpui_kit::{AssetSource, SharedString};

/// Serves Titanium's own SVGs first, then the bundled glyphs `Icon` draws at Titanium's weight, then everything the
/// bundled icon set has as it is (what the component library draws for itself).
pub(crate) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if let Some(svg) = crate::icon::embedded(path) {
            return Ok(Some(Cow::Borrowed(svg)));
        }
        if let Some(name) = path.strip_prefix(crate::icon::RESTROKED) {
            let bundled = gpui_kit::assets::AllAssets.load(&format!("icons/{name}"))?;
            return Ok(bundled.map(|svg| Cow::Owned(crate::icon::restroke(&svg))));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(path: &str) -> String {
        Assets.load(path).ok().flatten().map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
    }

    #[test]
    fn serves_own_restroked_and_bundled_glyphs() {
        assert!(text("icons/titanium/weapon.svg").contains("stroke-width=\"1.5\""));
        assert!(text("icons/titanium/lucide/check.svg").contains("stroke-width=\"2.25\""));
        assert!(text("icons/check.svg").contains("stroke-width=\"2\""));
        assert!(Assets.load("icons/titanium/lucide/no-such-glyph.svg").is_err());
    }
}
