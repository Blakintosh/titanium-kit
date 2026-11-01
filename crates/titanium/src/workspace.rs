//! The pieces of an app window's layout that sit between the title bar and the status bar: a row holding a sidebar and
//! one card, the card's top row, fixed gaps, a column that reports its size, and the plain line between two panes
//! (Apex's workbench). They are layout only; colour comes from the theme.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, WindowControlArea, canvas, div,
    px,
};

use crate::theme::Theme;

/// A size an element reports as it is drawn: width and height in px (0 until the first frame).
pub type Size = Rc<Cell<(f32, f32)>>;

/// A new, empty [`Size`].
pub fn size() -> Size {
    Rc::new(Cell::new((0., 0.)))
}

/// An invisible element over its parent that records the parent's size into `into` as it is drawn.
pub fn measure(into: &Size) -> impl IntoElement + use<> {
    let into = into.clone();
    canvas(move |bounds, _, _| into.set((f32::from(bounds.size.width), f32::from(bounds.size.height))), |_, (), _, _| {})
        .absolute()
        .size_full()
}

/// An empty strip `width` px wide that keeps it (a gutter, a margin).
pub fn gap(width: f32) -> impl IntoElement {
    div().flex_none().w(px(width))
}

/// The row under the title bar: a sidebar, then one card that runs to the window's right and bottom edges. The card's
/// own hairline is its seam with the sidebar and the title bar; the right and bottom ones fall just outside the window.
#[derive(IntoElement)]
pub struct WorkArea {
    sidebar: AnyElement,
    card: AnyElement,
}

impl WorkArea {
    pub fn new(sidebar: impl IntoElement, card: impl IntoElement) -> Self {
        WorkArea { sidebar: sidebar.into_any_element(), card: card.into_any_element() }
    }
}

impl RenderOnce for WorkArea {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(self.sidebar)
            .child(div().flex().flex_1().min_w_0().mr(px(-1.)).mb(px(-1.)).child(self.card))
    }
}

/// The card's top row, `height` px: the open tabs at the left, controls at the right, a hairline under it. Its empty
/// part drags the window.
#[derive(IntoElement)]
pub struct TopRow {
    height: f32,
    tabs: Option<AnyElement>,
    trailing: Vec<AnyElement>,
}

impl TopRow {
    pub fn new(height: f32) -> Self {
        TopRow { height, tabs: None, trailing: Vec::new() }
    }
    pub fn tabs(mut self, tabs: Option<AnyElement>) -> Self {
        self.tabs = tabs;
        self
    }
    pub fn trailing(mut self, child: impl IntoElement) -> Self {
        self.trailing.push(child.into_any_element());
        self
    }
}

impl RenderOnce for TopRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = Theme::get(cx).palette.border.hsla();
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(px(self.height))
            .px(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(line)
            .window_control_area(WindowControlArea::Drag)
            // The tabs take the row's whole height, so they read as cells of the bar.
            .child(div().flex().flex_1().min_w_0().h_full().items_center().overflow_hidden().children(self.tabs))
            // Each control blocks the drag region behind it, or Windows takes a press on it for a window drag and the
            // click never arrives (the same reason as the tab strip's).
            .children(self.trailing.into_iter().map(|c| div().flex().flex_none().occlude().child(c)))
    }
}

/// A column of the card that reports its size, either `width` px wide or taking the room that is left.
#[derive(IntoElement)]
pub struct Column {
    width: Option<f32>,
    size: Option<Size>,
    child: AnyElement,
}

impl Column {
    pub fn new(width: Option<f32>, child: impl IntoElement) -> Self {
        Column { width, size: None, child: child.into_any_element() }
    }
    pub fn measure(mut self, into: &Size) -> Self {
        self.size = Some(into.clone());
        self
    }
}

impl RenderOnce for Column {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let pane = div().relative().flex().flex_col().min_h_0().child(self.child).children(self.size.as_ref().map(measure));
        match self.width {
            Some(w) => pane.flex_none().w(px(w)),
            None => pane.flex_1().min_w_0(),
        }
    }
}

/// A pane handle laid over the seam between two panes in a row, taking no width: the panes meet edge to edge and the
/// handle's 8 px strip (its hairline in the middle) straddles the join, as a `SizedPane` handle does.
pub fn seam(handle: impl IntoElement) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .w(px(0.))
        .h_full()
        .child(div().absolute().top_0().bottom_0().left(px(-4.)).w(px(8.)).child(handle))
}

/// The 8 px strip between two panes that can't be dragged (the Preview layout's editor edge): the hairline alone.
pub fn static_handle(cx: &App) -> impl IntoElement + use<> {
    let line = Theme::get(cx).palette.border.hsla();
    div()
        .id("pane-line")
        .flex()
        .flex_none()
        .justify_center()
        .w(px(8.))
        .h_full()
        .child(div().w(px(1.)).h_full().bg(line))
}
