//! `ThumbTile`: one tile of an icon grid (a browser's thumbnails): an in-memory picture of any square size over a checkerboard, a few lines under it, the
//! selected one lit, a right-click menu and a drag source.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div, px,
};

use crate::lists::{ItemDrag, item_drag};
use crate::menu::MenuEntry;
use crate::menu_view::ContextMenuExt as _;
use crate::preview_parts::CheckerImage;
use crate::primitives::text;
use crate::theme::{Fg, Intent, Theme};
use crate::tokens::Text;

/// The look of one line under the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TileTone {
    #[default]
    Normal,
    /// The item should not be used (a model marked do-not-use).
    Danger,
    Dim,
}

/// The room a tile keeps around its picture (left + right), and the height of one line under it.
pub const TILE_MARGIN: u32 = 30;
pub const TILE_LINE: u32 = 18;

/// The tile's cell size for a picture `size` px square with `lines` lines under it: width, height.
pub fn tile_cell(size: u32, lines: usize) -> (u32, u32) {
    (size + TILE_MARGIN, size + TILE_MARGIN + TILE_LINE * u32::try_from(lines.max(1)).unwrap_or(1))
}

type Click = Rc<dyn Fn(&mut Window, &mut App)>;

/// One thumbnail of a browser's icon grid.
///
/// # Use when
/// A grid of pictures the app renders itself (models, materials): the picture is an in-memory image of the size the user picked.
/// # Don't use when
/// The picture is a file on disk shown at a fixed size: use `Thumbnail`. A list of names: use `ListRow`.
/// # Example
/// ```ignore
/// ThumbTile::new("model-3", picture, 128).line("p7_banner", TileTone::Normal).selected(true).drag(Some(payload)).menu(entries).on_click(|w, cx| …)
/// ```
#[derive(IntoElement)]
pub struct ThumbTile {
    id: ElementId,
    picture: Option<Arc<RenderImage>>,
    size: u32,
    lines: Vec<(SharedString, TileTone)>,
    selected: bool,
    outlined: bool,
    drag: Option<ItemDrag>,
    menu: Vec<MenuEntry>,
    on_click: Option<Click>,
}

impl ThumbTile {
    /// `size` is the picture's side in px (the browser's Icon Size); `None` draws the empty placeholder square.
    pub fn new(id: impl Into<ElementId>, picture: Option<Arc<RenderImage>>, size: u32) -> Self {
        ThumbTile { id: id.into(), picture, size, lines: Vec::new(), selected: false, outlined: false, drag: None, menu: Vec::new(), on_click: None }
    }

    /// A line under the picture (the first one names the tile for assistive tech).
    pub fn line(mut self, text: impl Into<SharedString>, tone: TileTone) -> Self {
        self.lines.push((text.into(), tone));
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A 3 px accent outline (the browser's "current" item).
    pub fn outlined(mut self, outlined: bool) -> Self {
        self.outlined = outlined;
        self
    }

    /// The tile can be dragged out with `payload`; `None`, it cannot.
    pub fn drag(mut self, payload: Option<ItemDrag>) -> Self {
        self.drag = payload;
        self
    }

    /// The right-click menu; no entries, no menu.
    pub fn menu(mut self, entries: Vec<MenuEntry>) -> Self {
        self.menu = entries;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ThumbTile {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        #[allow(clippy::cast_precision_loss)]
        let side = px(self.size as f32);
        let (w, h) = tile_cell(self.size, self.lines.len());
        let picture_id = SharedString::from(format!("{}-picture", self.id));
        let picture = div().w(side).h(side).flex_none().overflow_hidden().border_1().border_color(p.border.hsla()).bg(p.sunken.hsla()).child(match self.picture {
            Some(image) => CheckerImage::new(picture_id, Some(image)).into_any_element(),
            None => div().size_full().into_any_element(),
        });
        let name = self.lines.first().map(|(t, _)| t.clone()).unwrap_or_default();
        let mut labels = div().w(side).flex().flex_col().items_center();
        for (line, tone) in self.lines {
            let mut label = text(Text::Caption, line).truncate();
            match tone {
                TileTone::Normal => {}
                TileTone::Danger => label = label.intent(Intent::Danger),
                TileTone::Dim => label = label.fg(Fg::Muted),
            }
            labels = labels.child(div().w(side).flex().justify_center().child(label));
        }
        #[allow(clippy::cast_precision_loss)]
        let mut cell = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(name)
            .aria_selected(self.selected)
            .test_support()
            .w(px(w as f32))
            .h(px(h as f32))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0))
            .pt(px(8.0))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover.hsla()))
            .child(picture)
            .child(labels);
        if let Some(handler) = self.on_click {
            cell = cell.on_click(move |_, window, cx| handler(window, cx));
        }
        if let Some(payload) = self.drag {
            cell = item_drag(cell, payload);
        }
        if self.selected {
            cell = cell.bg(p.accent.with_alpha(0.15).hsla());
        }
        if self.outlined {
            cell = cell.border_3().border_color(p.accent.hsla());
        }
        if self.menu.is_empty() { cell.into_any_element() } else { cell.context_menu(Rc::new(self.menu)).into_any_element() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_is_the_picture_plus_its_margin_and_one_line_per_text() {
        assert_eq!(tile_cell(150, 1), (180, 198));
        assert_eq!(tile_cell(150, 0), (180, 198), "an empty tile keeps one line");
        assert_eq!(tile_cell(64, 3), (94, 148));
    }
}
