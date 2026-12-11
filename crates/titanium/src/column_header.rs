//! `ColumnHeader`: the captions of a list's columns, each with a drag handle on its right edge that reports the width the pointer took the column to
//! (a `QHeaderView` with interactive sections). The app keeps the widths and gives them back; rows line up under the header with
//! [`crate::lists::ListRow::title_width`] or a grid's column widths.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    div, px,
};

use crate::primitives::text;
use crate::splitter::{Edge, Splitter};
use crate::theme::{Fg, Theme};
use crate::tokens::{Space, Text};

type Resized = Rc<dyn Fn(usize, f32, &mut Window, &mut App)>;

/// The width column `index` takes when the pointer asks for `wanted` px: whole pixels within `min..=max`. Pure, so an app can keep its model of the widths
/// where its tests reach it.
pub fn clamp_width(wanted: f32, min: f32, max: f32) -> f32 {
    wanted.clamp(min, max).round()
}

/// A header row of captions with a drag handle after each.
///
/// # Use when
/// A list or tree whose columns the user can widen (Radiant's Graph pane tree).
/// # Don't use when
/// The columns are fixed: a plain row of captions.
/// # Example
/// ```ignore
/// ColumnHeader::new("graph-columns", ["Graph", "Curves"], [180., 120.]).on_resize(|column, width, window, cx| keep(column, width))
/// ```
#[derive(IntoElement)]
pub struct ColumnHeader {
    id: ElementId,
    labels: Vec<SharedString>,
    widths: Vec<f32>,
    min: f32,
    max: f32,
    on_resize: Option<Resized>,
}

impl ColumnHeader {
    /// `labels` and `widths` (px) are one per column; a column without a width takes 120.
    pub fn new(id: impl Into<ElementId>, labels: impl IntoIterator<Item = impl Into<SharedString>>, widths: impl IntoIterator<Item = f32>) -> Self {
        ColumnHeader {
            id: id.into(),
            labels: labels.into_iter().map(Into::into).collect(),
            widths: widths.into_iter().collect(),
            min: 24.,
            max: 800.,
            on_resize: None,
        }
    }
    /// The narrowest and widest a column can be dragged to (default 24 to 800 px).
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }
    /// Called with the column's index and its new width as the pointer moves (already within [`ColumnHeader::range`]).
    pub fn on_resize(mut self, handler: impl Fn(usize, f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_resize = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ColumnHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (min, max) = (self.min, self.max);
        let cells = self.labels.into_iter().enumerate().map(|(i, label)| {
            let width = self.widths.get(i).copied().unwrap_or(120.);
            // No line at rest: the labels' own spacing sets the columns apart, and the handle lights under the pointer.
            let mut handle = Splitter::new(SharedString::from(format!("{}-handle-{i}", self.id)), Edge::Leading, width, min, max)
                .label(SharedString::from(format!("Resize the {label} column")));
            if let Some(resize) = self.on_resize.clone() {
                handle = handle.on_resize(move |w, window, cx| resize(i, clamp_width(w, min, max), window, cx));
            }
            div()
                .id(SharedString::from(format!("{}-column-{i}", self.id)))
                .role(Role::ColumnHeader)
                .aria_label(label.clone())
                .test_support()
                .relative()
                .flex_none()
                .w(px(width))
                .h_full()
                .flex()
                .items_center()
                .child(text(Text::Caption, label).fg(Fg::Subtle).truncate())
                .child(div().absolute().top_0().bottom_0().right(px(-4.)).child(handle))
        }).collect::<Vec<_>>();
        div()
            .id(self.id)
            .flex()
            .items_center()
            .h(px(22.))
            .px(Space::S3.px())
            .gap(Space::S3.px())
            .border_b_1()
            .border_color(p.border.hsla())
            .children(cells)
    }
}
