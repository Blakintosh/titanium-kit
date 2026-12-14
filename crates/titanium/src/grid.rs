//! L3 `DataGrid`: rows of cells under a header, with a first column that stays put while the others scroll sideways.
//! Rows are virtualised (only those in view are built) and so are columns (only those in view, plus a buffer), so a
//! grid of 400 rows by hundreds of columns costs what is on screen.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Hsla, Rgba, App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, UniformListScrollHandle, Window, div, px, uniform_list,
};

use crate::hscroll::{HScroll, HScrollBar};
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::menu_view::{MenuSource, area_menu};
use crate::lists::{ClickKind, click_kind};
use crate::theme::Theme;
use crate::tokens::Text;

/// What a [`DataGrid`] keeps between frames: where it is scrolled, down and sideways.
#[derive(Clone, Debug, Default)]
pub struct GridState {
    rows: UniformListScrollHandle,
    columns: HScroll,
}

impl GridState {
    pub fn new() -> Self {
        GridState::default()
    }

    /// Back to the first row and the first column (a new table opens there).
    pub fn reset(&self) {
        self.columns.reset();
        self.rows.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
    }

    /// Scrolls just enough to show `row`.
    pub fn reveal_row(&self, row: usize) {
        self.rows.scroll_to_item(row, gpui_kit::ScrollStrategy::Nearest);
    }

    /// Scrolls sideways just enough to show the scrolling column `left..left + width` (px from the first scrolling
    /// column's left edge).
    pub fn reveal_column(&self, left: f32, width: f32) -> bool {
        self.columns.reveal(left, width)
    }

    /// How wide the scrolling part was when last drawn (0 before it has been): views that share it out among their
    /// columns read it.
    pub fn viewport_width(&self) -> f32 {
        self.columns.viewport()
    }

    pub fn columns(&self) -> &HScroll {
        &self.columns
    }
}

type Header = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;
type Lead = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;
type CellFn = Rc<dyn Fn(usize, usize, &mut Window, &mut App) -> AnyElement>;
type Flag = Rc<dyn Fn(usize) -> bool>;
type Name = Rc<dyn Fn(usize, usize, &App) -> SharedString>;
type Marks = Rc<dyn Fn(usize, usize, &App) -> CellMark>;
type Fills = Rc<dyn Fn(usize, usize, &App) -> Option<CellFill>>;
type RowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// What a cell wears besides its content: a change bar on its left edge (the value differs from where the session
/// began) and a ⚠ at its right with the problem as its tooltip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellMark {
    pub changed: bool,
    pub problem: Option<SharedString>,
}

/// A colour cell: the whole cell (padding included) is filled with a colour taken from data, not a theme token, and
/// optionally carries a text in a colour the caller picks to contrast with it (Radiant's BackgroundRole and
/// ForegroundRole). Give it through [`DataGrid::cell_fills`]. With a text, the cell's own element is replaced by the
/// text; without one, the cell's element stays and is drawn over the colour (so it keeps its clicks), and should be
/// transparent to let the fill show.
/// A selected row tints the fill with the accent and a hover lightens or darkens it, so both stay visible.
#[derive(Clone, Debug, PartialEq)]
pub struct CellFill {
    pub color: Hsla,
    pub text: Option<SharedString>,
    /// `None` is the theme's text colour.
    pub text_color: Option<Hsla>,
}

impl CellFill {
    /// A fill from 8-bit sRGB channels.
    pub fn rgb(r: u8, g: u8, b: u8) -> Self {
        CellFill { color: rgb_hsla(r, g, b), text: None, text_color: None }
    }

    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// The text's colour, from 8-bit sRGB channels.
    pub fn text_rgb(mut self, r: u8, g: u8, b: u8) -> Self {
        self.text_color = Some(rgb_hsla(r, g, b));
        self
    }
}

fn rgb_hsla(r: u8, g: u8, b: u8) -> Hsla {
    Rgba { r: f32::from(r) / 255., g: f32::from(g) / 255., b: f32::from(b) / 255., a: 1. }.into()
}

/// The text of a filled cell, in the caller's colour (or `ink`).
fn fill_text(fill: &CellFill, (size, line, family): (gpui_kit::Pixels, gpui_kit::Pixels, &'static str), ink: Hsla) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(size)
        .line_height(line)
        .font_family(family)
        .text_color(fill.text_color.unwrap_or(ink))
        .children(fill.text.clone())
}

/// What sits over a fill: an accent tint with an inset accent edge when its row is selected, and a lighter accent tint
/// on hover, so neither disappears into the fill's own colour.
fn fill_overlay(row: usize, col: usize, selected: bool, accent: crate::color::Oklch) -> impl IntoElement {
    let (tint, edge) = if selected { (0.28, 2.) } else { (0., 1.) };
    div()
        .id(SharedString::from(format!("fill-{row}-{col}")))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .when(selected, |d| d.bg(accent.with_alpha(tint).hsla()).border(px(edge)).border_color(accent.hsla()))
        .hover(move |d| d.bg(accent.with_alpha(if selected { 0.36 } else { 0.18 }).hsla()).border(px(edge)).border_color(accent.hsla()))
}

/// A grid: a header row, then a row per item, each with a fixed first cell (the item's name) and a cell per column.
/// The first column stays while the rest scroll sideways (Shift+wheel, a sideways wheel, or the bar under the grid);
/// the rows scroll down. Cells are the app's elements, built only while in view; a cell of a row's editor is drawn
/// the way the editor draws itself.
///
/// # Use when
/// Many assets by many properties: table mode, compare.
/// # Don't use when
/// One column of rows: use `VirtualList`. A short table inside a form row: use `RecordTable`.
/// # Example
/// ```ignore
/// DataGrid::new("table", "Assets", &self.grid, rows.len(), 250., widths)
///     .header(move |c, _, _| text(Text::BodyStrong, names[c].clone()).into_any_element())
///     .lead(move |r, _, _| text(Text::Mono, rows[r].clone()).into_any_element())
///     .cell(move |r, c, window, cx| cell(r, c, window, cx))
/// ```
#[derive(IntoElement)]
pub struct DataGrid {
    id: ElementId,
    label: SharedString,
    state: GridState,
    rows: usize,
    lead_width: f32,
    widths: Rc<[f32]>,
    row_height: f32,
    header_height: f32,
    lead_header: Option<AnyElement>,
    header: Option<Header>,
    lead: Option<Lead>,
    cell: Option<CellFn>,
    selected: Option<Flag>,
    names: Option<Name>,
    marks: Option<Marks>,
    fills: Option<Fills>,
    empty: Option<SharedString>,
    on_row_click: Option<RowHandler>,
    on_row_double_click: Option<RowHandler>,
    menu: Option<MenuSource>,
    buffer: f32,
    editing: Option<(usize, usize)>,
}

impl DataGrid {
    /// `lead_width` is the fixed first column's width; `widths` the scrolling columns', in px.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        state: &GridState,
        rows: usize,
        lead_width: f32,
        widths: impl Into<Rc<[f32]>>,
    ) -> Self {
        let widths: Rc<[f32]> = widths.into();
        let widest = widths.iter().copied().fold(0., f32::max);
        DataGrid {
            id: id.into(),
            label: label.into(),
            state: state.clone(),
            rows,
            lead_width,
            widths,
            row_height: 32.,
            header_height: 38.,
            lead_header: None,
            header: None,
            lead: None,
            cell: None,
            selected: None,
            names: None,
            marks: None,
            fills: None,
            empty: None,
            on_row_click: None,
            on_row_double_click: None,
            menu: None,
            // Columns this far either side of the pane are built too, so a sideways scroll shows them at once.
            buffer: widest.max(240.),
            editing: None,
        }
    }

    /// Row height in px (32 by default).
    pub fn row_height(mut self, height: f32) -> Self {
        self.row_height = height;
        self
    }

    /// Header height in px (38 by default).
    pub fn header_height(mut self, height: f32) -> Self {
        self.header_height = height;
        self
    }

    /// The fixed first column's header (a select-all checkbox, "Property").
    pub fn lead_header(mut self, header: impl IntoElement) -> Self {
        self.lead_header = Some(header.into_any_element());
        self
    }

    /// Column `c`'s header.
    pub fn header(mut self, header: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.header = Some(Rc::new(header));
        self
    }

    /// Row `r`'s first cell.
    pub fn lead(mut self, lead: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.lead = Some(Rc::new(lead));
        self
    }

    /// Row `r`'s cell in column `c`.
    pub fn cell(mut self, cell: impl Fn(usize, usize, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.cell = Some(Rc::new(cell));
        self
    }

    /// Rows drawn as selected (a ticked row).
    pub fn selected(mut self, selected: impl Fn(usize) -> bool + 'static) -> Self {
        self.selected = Some(Rc::new(selected));
        self
    }

    /// Each cell's accessible name ("Damage: 40"): screen readers read it, Chase finds the cell by it.
    pub fn cell_names(mut self, name: impl Fn(usize, usize, &App) -> SharedString + 'static) -> Self {
        self.names = Some(Rc::new(name));
        self
    }

    /// Each cell's marks: a 2 x 18 change bar at its left edge and a ⚠ with the problem at its right.
    pub fn cell_marks(mut self, marks: impl Fn(usize, usize, &App) -> CellMark + 'static) -> Self {
        self.marks = Some(Rc::new(marks));
        self
    }

    /// Each cell's colour fill, or `None` for an ordinary cell: see [`CellFill`].
    pub fn cell_fills(mut self, fills: impl Fn(usize, usize, &App) -> Option<CellFill> + 'static) -> Self {
        self.fills = Some(Rc::new(fills));
        self
    }

    /// Runs with the row's index when a row is clicked (select it).
    pub fn on_row_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_row_click = Some(Rc::new(handler));
        self
    }

    /// Runs with the row's index on the second click of a double-click (open it). The first click still runs
    /// `on_row_click`, so the row is selected first. Controls inside cells that handle their own click are not affected.
    pub fn on_row_double_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_row_double_click = Some(Rc::new(handler));
        self
    }

    /// The grid-level right-click menu, built when it opens: a right-click anywhere in the grid opens it, on the empty
    /// area below the rows and on an empty grid included. No entries, no menu.
    pub fn context_menu(mut self, entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Self {
        self.menu = Some(Rc::new(move |window, cx| Rc::new(entries(window, cx))));
        self
    }

    /// What the grid says when it has no rows: one plain sentence.
    pub fn empty(mut self, message: impl Into<SharedString>) -> Self {
        self.empty = Some(message.into());
        self
    }

    /// The cell (row, column) whose editor is open: an in-place field the `cell` closure returns for it. The grid
    /// gives that element the cell's whole width (a field sizes to its text otherwise) and keeps a left press in it
    /// to itself, so the row under it never starts a click: `on_row_click` would select the row, or close the editor
    /// the press was aimed at. The cell's fill is not drawn while it edits. Chase finds it as `#cell-editor-{row}-{col}`.
    pub fn editing(mut self, cell: Option<(usize, usize)>) -> Self {
        self.editing = cell;
        self
    }
}

/// The open editor of cell (`r`, `c`) ([`DataGrid::editing`]): the cell's width and height, its control stretched
/// across, and a left press that goes no further (the control under the pointer has had it first).
fn edit_host(r: usize, c: usize, editor: AnyElement) -> AnyElement {
    div()
        .id(SharedString::from(format!("cell-editor-{r}-{c}")))
        .test_support()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(editor)
        .into_any_element()
}

impl RenderOnce for DataGrid {
    #[allow(clippy::too_many_lines, reason = "one grid: header, rows, bar")]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let scroll = self.state.columns.clone();
        let content: f32 = self.widths.iter().sum();
        let (range, before, after) = scroll.visible(&self.widths, self.buffer);
        let offset = scroll.offset();
        let hairline = p.border.hsla();
        let (danger, caution) = (p.danger.hsla(), p.caution.hsla());
        let lead_width = self.lead_width;
        let widths = self.widths.clone();
        let (accent, default_ink) = (p.accent, p.fg.hsla());
        let text_style = {
            let (size, line, _, face) = Text::Mono.metrics();
            (size, line, face.family())
        };

        // The scrolling part of a row (or the header): the cells in view, shifted by the offset.
        let strip = Rc::new({
            let range = range.clone();
            move |cells: Vec<AnyElement>, names: Option<(usize, &Name, Option<&Marks>, &App)>, fills: Option<(&Fills, bool)>, editing: Option<usize>| {
                let mut inner =
                    div().flex().flex_row().flex_none().h_full().ml(px(-offset)).child(div().flex_none().w(px(before)));
                for (cell, c) in cells.into_iter().zip(range.clone()) {
                    let mark = names.and_then(|(r, _, m, cx)| m.map(|m| m(r, c, cx))).unwrap_or_default();
                    let mut base = div()
                        .flex_none()
                        .relative()
                        .w(px(widths[c]))
                        .h_full()
                        .min_w_0()
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .border_r_1()
                        .border_color(hairline);
                    let help = mark.problem.clone();
                    // The cell being edited shows its editor, never a fill over it.
                    let fill = match (names, fills) {
                        (Some((r, _, _, cx)), Some((f, selected))) if editing != Some(c) => f(r, c, cx).map(|fill| (fill, selected, r)),
                        _ => None,
                    };
                    // A fill with text replaces the cell's element; a fill without text keeps it (its button, its
                    // selection and double-click) drawn over the colour.
                    let cell = match &fill {
                        Some((fill, ..)) if fill.text.is_some() => fill_text(fill, text_style, default_ink).into_any_element(),
                        _ => cell,
                    };
                    if let Some((fill, selected, r)) = &fill {
                        base = base.bg(fill.color).child(fill_overlay(*r, c, *selected, accent));
                    }
                    base = match mark.problem {
                        Some(problem) => base.child(div().flex_1().min_w_0().child(cell)).child(
                            div()
                                .id(SharedString::from(format!("mark-{c}")))
                                .flex_none()
                                .ml(px(4.))
                                .text_color(danger)
                                .role(Role::Image)
                                .aria_label(problem.clone())
                                .test_support()
                                .tooltip(move |window, cx| {
                                    crate::tooltip::view(problem.clone(), window, cx)
                                })
                                .child(Icon::Warning.small()),
                        ),
                        None => base.child(cell),
                    };
                    if mark.changed {
                        base = base.child(
                            div().absolute().left_0().top_0().h_full().flex().items_center().child(div().w(px(2.)).h(px(18.)).bg(caution)),
                        );
                    }
                    inner = inner.child(match names {
                        Some((r, f, _, cx)) => base
                            .id(SharedString::from(format!("cell-{r}-{c}")))
                            .role(Role::Cell)
                            .aria_label(f(r, c, cx))
                            // The cell's problem is its help text (AP-TBL-34).
                            .when_some(help, |cell, help| cell.aria_description(help))
                            .test_support()
                            .into_any_element(),
                        None => base.into_any_element(),
                    });
                }
                inner.child(div().flex_none().w(px(after)))
            }
        });
        let lead_cell = move |child: AnyElement| {
            div()
                .flex_none()
                .w(px(lead_width))
                .h_full()
                .px(px(8.))
                .flex()
                .items_center()
                .overflow_hidden()
                .border_r_1()
                .border_color(hairline)
                .child(child)
        };

        let header_cells: Vec<AnyElement> = match &self.header {
            Some(h) => range.clone().map(|c| h(c, window, cx)).collect(),
            None => range.clone().map(|_| div().into_any_element()).collect(),
        };
        let header = div()
            .flex()
            .flex_row()
            .w_full()
            .h(px(self.header_height))
            .flex_none()
            .border_b_1()
            .border_color(p.border.hsla())
            .bg(p.sunken.hsla())
            .child(lead_cell(self.lead_header.unwrap_or_else(|| div().into_any_element())))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(strip(header_cells, None, None, None))
                    .child(crate::hscroll::measure(scroll.clone(), content)),
            );

        let (size, line, _, face) = Text::Body.metrics();
        let body = if self.rows == 0 {
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .items_center()
                .justify_center()
                .px(px(24.))
                .text_size(size)
                .line_height(line)
                .font_family(face.family())
                .text_color(p.subtle.hsla())
                .children(self.empty)
                .into_any_element()
        } else {
            let (lead, cell, selected, names) = (self.lead.clone(), self.cell.clone(), self.selected.clone(), self.names.clone());
            let marks = self.marks.clone();
            let fills = self.fills.clone();
            let (on_click, on_double) = (self.on_row_click.clone(), self.on_row_double_click.clone());
            let editing = self.editing;
            let row_height = self.row_height;
            let range = range.clone();
            // A selected row: the accent wash and a 3 px bar at its left edge (the bar is what reaches 3:1 in every
            // theme). A row that can be clicked lights faintly under the pointer.
            let (selected_bg, bar, hover) = (crate::primitives::selection_wash(cx), p.accent.hsla(), crate::primitives::whisper(cx));
            let strip = strip.clone();
            let list = uniform_list("grid-rows", self.rows, move |rows, window, cx| {
                rows.map(|r| {
                    let first = lead.as_ref().map_or_else(|| div().into_any_element(), |l| l(r, window, cx));
                    let editing_col = editing.filter(|(er, _)| *er == r).map(|(_, ec)| ec);
                    let cells: Vec<AnyElement> = match &cell {
                        Some(f) => range
                            .clone()
                            .map(|c| {
                                let element = f(r, c, window, cx);
                                if editing_col == Some(c) { edit_host(r, c, element) } else { element }
                            })
                            .collect(),
                        None => range.clone().map(|_| div().into_any_element()).collect(),
                    };
                    let mut row = div()
                        .id(("grid-row", r))
                        .role(Role::Row)
                        .flex()
                        .flex_row()
                        .w_full()
                        .h(px(row_height))
                        .border_b_1()
                        .border_color(hairline);
                    let is_selected = selected.as_ref().is_some_and(|s| s(r));
                    if is_selected {
                        row = row.relative().bg(selected_bg).child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(bar));
                    } else if on_click.is_some() {
                        row = row.hover(move |s| s.bg(hover));
                    }
                    if on_click.is_some() || on_double.is_some() {
                        let (single, double) = (on_click.clone(), on_double.clone());
                        let has_double = double.is_some();
                        row = row.cursor_pointer().on_click(move |event, window, cx| {
                            let handler = match click_kind(event.click_count(), has_double) {
                                ClickKind::Double => &double,
                                ClickKind::Single => &single,
                            };
                            if let Some(handler) = handler {
                                handler(r, window, cx);
                            }
                        });
                    }
                    row.child(lead_cell(first))
                        .child(div().flex_1().min_w_0().h_full().overflow_hidden().child(strip(cells, names.as_ref().map(|n| (r, n, marks.as_ref(), &*cx)), fills.as_ref().map(|f| (f, is_selected)), editing_col)))
                        .into_any_element()
                })
                .collect()
            })
            .size_full()
            .track_scroll(&self.state.rows);
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .child(crate::list::with_scrollbar(list, &self.state.rows))
                .into_any_element()
        };

        let menu = self.menu.clone();
        let grid = div()
            .id(self.id)
            .role(Role::Grid)
            .aria_label(self.label)
            .test_support()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(body)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .child(div().flex_none().w(px(lead_width)))
                    .child(HScrollBar::new(SharedString::from("grid-hscroll"), &scroll)),
            )
            .child(crate::hscroll::wheel_catcher(scroll));
        match menu {
            Some(menu) => area_menu(grid, menu).into_any_element(),
            None => grid.into_any_element(),
        }
    }
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    #[test]
    fn a_fill_is_opaque_and_carries_its_text() {
        let fill = CellFill::rgb(255, 0, 0).text("1 0 0").text_rgb(255, 255, 255);
        assert!((fill.color.a - 1.).abs() < f32::EPSILON);
        assert_eq!(fill.text.as_deref(), Some("1 0 0"));
        assert_eq!(fill.text_color, Some(rgb_hsla(255, 255, 255)));
        assert_eq!(CellFill::rgb(1, 2, 3).text, None);
    }

    #[test]
    fn channels_map_to_the_same_srgb() {
        let c = Rgba::from(rgb_hsla(51, 102, 204));
        assert!((c.r - 0.2).abs() < 0.002 && (c.g - 0.4).abs() < 0.002 && (c.b - 0.8).abs() < 0.002, "{c:?}");
    }
}
