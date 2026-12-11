//! `KeyMatrix`: a section whose keys are a grid of two names, shown as a grid of squares.

use std::rc::Rc;

use gpui_kit::base::input::Escape;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use crate::focus::FocusRing as _;
use crate::theme::Theme;
use crate::tokens::{Radius, Text};

/// What a square holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatrixCellState {
    /// A property with its value as the asset has it.
    #[default]
    Value,
    /// Changed this session (a caution border).
    Changed,
    /// The value has a problem (danger text).
    Problem,
    /// No property here, or one the deffile hides for this asset: an empty square.
    None,
}

/// One square: its text (already shortened by the app), its tooltip, its state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatrixCell {
    pub text: SharedString,
    pub tip: SharedString,
    pub state: MatrixCellState,
}

type Select = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// A grid of squares: a blank corner, the column titles across the top, the row titles down the left, and a square
/// per key. One square is selected; the app shows its editor under the grid.
///
/// Keys (the grid owns the arrows): ←→↑↓ move one square, stopping at the edges; Home/End go to the row's first or
/// last column; Delete or Backspace clear the selected value; Enter or F2 go to the editor.
///
/// # Use when
/// A section's keys are a grid of two names ("Zombie" × "Head fatal").
/// # Don't use when
/// The keys are a plain list: use `PropertyRow`s.
/// # Example
/// ```ignore
/// KeyMatrix::new("hit-locations", "Damage by location", rows, columns, cells).selected(Some((0, 1))).on_select(…)
/// ```
#[derive(IntoElement)]
pub struct KeyMatrix {
    id: ElementId,
    label: SharedString,
    rows: Vec<SharedString>,
    columns: Vec<SharedString>,
    cells: Vec<MatrixCell>,
    selected: Option<(usize, usize)>,
    on_select: Option<Select>,
    on_clear: Option<Act>,
    on_edit: Option<Act>,
    editor: Option<(SharedString, AnyElement)>,
}

/// A square's side.
const SQUARE: f32 = 34.;
/// The editor bar under the grid, and the label beside the editor in it.
pub const BAR_HEIGHT: f32 = 56.;
pub const BAR_LABEL: f32 = 180.;

impl KeyMatrix {
    /// `cells` are row-major, `rows.len() × columns.len()` of them.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        rows: Vec<SharedString>,
        columns: Vec<SharedString>,
        cells: Vec<MatrixCell>,
    ) -> Self {
        KeyMatrix {
            id: id.into(),
            label: label.into(),
            rows,
            columns,
            cells,
            selected: None,
            on_select: None,
            on_clear: None,
            on_edit: None,
            editor: None,
        }
    }

    pub fn selected(mut self, selected: Option<(usize, usize)>) -> Self {
        self.selected = selected;
        self
    }

    /// A press on a square, or an arrow, selected (row, column).
    pub fn on_select(mut self, handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Delete or Backspace on the selected square.
    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Rc::new(handler));
        self
    }

    /// Enter or F2: the keyboard goes to the selected square's editor.
    pub fn on_edit(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_edit = Some(Rc::new(handler));
        self
    }

    /// The selected square's editor, in the bar under the grid: `label` ("Row · Column") in a 180 px column, then the
    /// editor. Esc in the editor (when it did not use the key) brings the keyboard back to the grid.
    pub fn editor(mut self, label: impl Into<SharedString>, editor: AnyElement) -> Self {
        self.editor = Some((label.into(), editor));
        self
    }

    /// The grid's height: a title row and a row of squares per row name.
    pub fn height(rows: usize) -> f32 {
        SQUARE * (rows + 1) as f32
    }

    /// The height the form reserves for the matrix's row (AP-MTX-05): the grid, the editor bar and 20 px around.
    pub fn row_height(rows: usize) -> f32 {
        Self::height(rows) + BAR_HEIGHT + 20.
    }
}

/// Where a key moves the selection from `at` in a `rows × columns` grid; `None` when it isn't a move.
pub(crate) fn moved(key: &str, at: (usize, usize), rows: usize, columns: usize) -> Option<(usize, usize)> {
    let (r, c) = at;
    match key {
        "left" => Some((r, c.saturating_sub(1))),
        "right" => Some((r, (c + 1).min(columns.saturating_sub(1)))),
        "up" => Some((r.saturating_sub(1), c)),
        "down" => Some(((r + 1).min(rows.saturating_sub(1)), c)),
        "home" => Some((r, 0)),
        "end" => Some((r, columns.saturating_sub(1))),
        _ => None,
    }
}

impl RenderOnce for KeyMatrix {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let focus = crate::focus::handle(&self.id, true, window, cx);
        let (cap_size, cap_line, _, ui) = Text::Caption.metrics();
        let columns = self.columns.len();
        let rows_n = self.rows.len();
        // How many characters a square holds: its width as last drawn (every square is the same width) over the mono
        // face's advance. A value longer than that shows its tail after an ellipsis, never a letter cut in half.
        let square_w: gpui_kit::Entity<f32> =
            window.use_keyed_state(gpui_kit::ElementId::from(SharedString::from(format!("{}-square-w", self.id))), cx, |_, _| 0.);
        let fit = {
            let (size, _, _, mono) = Text::MonoSmall.metrics();
            let run = gpui_kit::TextRun { len: 1, font: gpui_kit::font(mono.family()), color: gpui_kit::Hsla::default(), background_color: None, underline: None, strikethrough: None };
            let advance = f32::from(window.text_system().layout_line("0", size, &[run], None).width).max(1.);
            let w = *square_w.read(cx);
            // 2 px around the frame, 1 px edge and 4 px inside, each side.
            if w > 0. { Some(((w - 14.) / advance).floor().max(2.) as usize) } else { None }
        };
        let title = |text: SharedString, end: bool| {
            div()
                .flex_1()
                .min_w_0()
                .h(px(SQUARE))
                .px(px(4.))
                .flex()
                .items_center()
                .when_end(end)
                .text_size(cap_size)
                .line_height(cap_line)
                .font_family(ui.family())
                .text_color(p.muted.hsla())
                .child(div().truncate().child(text))
        };
        let mut header = div().flex().w_full().child(title(SharedString::default(), false));
        for c in &self.columns {
            header = header.child(title(c.clone(), false));
        }
        let mut grid = div().flex().flex_col().w_full().child(header);
        for (r, row_name) in self.rows.iter().enumerate() {
            let mut line_el = div().flex().w_full().child(title(row_name.clone(), true));
            for (c, column) in self.columns.iter().enumerate() {
                let cell = self.cells.get(r * columns + c).cloned().unwrap_or_default();
                let label = SharedString::from(format!("{row_name} · {column}"));
                let select = self.on_select.clone().map(|select| {
                    let focus = focus.clone();
                    move |window: &mut Window, cx: &mut App| {
                        focus.focus(window, cx);
                        select(r, c, window, cx);
                    }
                });
                let measure = (r == 0 && c == 0).then(|| square_w.clone());
                line_el = line_el.child(square(r * columns + c, label, cell, self.selected == Some((r, c)), select, fit, measure, cx));
            }
            grid = grid.child(line_el);
        }
        let (select, clear, edit, at) = (self.on_select, self.on_clear, self.on_edit, self.selected);
        let grid_focus = focus.clone();
        let grid = div()
            .id(self.id)
            .role(Role::Grid)
            .aria_label(self.label)
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
            .w_full()
            .rounded(Radius::Sm.px())
            .on_key_down(move |event, window, cx| {
                let k = &event.keystroke;
                if k.modifiers.modified() {
                    return;
                }
                let at = at.unwrap_or((0, 0));
                if let Some(to) = moved(k.key.as_str(), at, rows_n, columns) {
                    cx.stop_propagation();
                    if let Some(select) = &select {
                        select(to.0, to.1, window, cx);
                    }
                } else if matches!(k.key.as_str(), "delete" | "backspace") {
                    cx.stop_propagation();
                    if let Some(clear) = &clear {
                        clear(window, cx);
                    }
                } else if matches!(k.key.as_str(), "enter" | "f2") {
                    cx.stop_propagation();
                    if let Some(edit) = &edit {
                        edit(window, cx);
                    }
                }
            })
            .child(grid);
        let Some((label, editor)) = self.editor else { return grid.into_any_element() };
        let (back, back_key) = (grid_focus.clone(), grid_focus);
        let bar = div()
            .h(px(BAR_HEIGHT))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .on_action(move |_: &Escape, window, cx| back.focus(window, cx))
            .on_key_down(move |event, window, cx| {
                if crate::focus::is_press(event, &["escape"]) {
                    cx.stop_propagation();
                    back_key.focus(window, cx);
                }
            })
            .child(
                div()
                    .flex_none()
                    .w(px(BAR_LABEL))
                    .truncate()
                    .text_size(cap_size)
                    .line_height(cap_line)
                    .font_family(ui.family())
                    .text_color(p.muted.hsla())
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(editor));
        div().w_full().flex().flex_col().child(grid).child(bar).into_any_element()
    }
}

/// One square: its frame by state, its text, its tooltip; a press selects it (an empty square takes none).
fn square(
    index: usize,
    label: SharedString,
    cell: MatrixCell,
    selected: bool,
    select: Option<impl Fn(&mut Window, &mut App) + 'static>,
    fit: Option<usize>,
    measure: Option<gpui_kit::Entity<f32>>,
    cx: &App,
) -> impl IntoElement {
    let p = Theme::get(cx).palette;
    let (size, line, _, mono) = Text::MonoSmall.metrics();
    let none = cell.state == MatrixCellState::None;
    let mut square = div()
        .id(("square", index))
        .role(Role::Cell)
        .aria_label(label)
        .aria_selected(selected)
        .test_support()
        .flex_1()
        .min_w_0()
        .h(px(SQUARE))
        .p(px(2.))
        .child(
            div()
                .size_full()
                .px(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(Radius::Xs.px())
                .border_width(selected)
                .border_color(match (selected, cell.state) {
                    (true, _) => p.accent.hsla(),
                    (false, MatrixCellState::Changed) => p.caution.hsla(),
                    (false, MatrixCellState::None) => p.border.with_alpha(0.).hsla(),
                    _ => p.border.hsla(),
                })
                // A filled square is a well holding its value; an empty one keeps a whisper of the recess, so the grid
                // reads without a grid being drawn.
                .when_bg(Some(if selected {
                    p.accent.with_alpha(0.16).hsla()
                } else if none {
                    p.sunken.hsla().opacity(0.4)
                } else {
                    p.sunken.hsla()
                }))
                .text_size(size)
                .line_height(line)
                .font_family(mono.family())
                .text_color(if cell.state == MatrixCellState::Problem { p.danger.hsla() } else { p.fg.hsla() })
                .child(
                    // Too long for the square: the front is cut, so the tail (the file, not the folder) shows, after
                    // an ellipsis once the square's width is known.
                    div()
                        .max_w_full()
                        .flex()
                        .justify_end()
                        .overflow_hidden()
                        .child(div().flex_none().whitespace_nowrap().child(match fit {
                            Some(fit) => SharedString::from(super::trim_front(&cell.text, fit)),
                            None => cell.text.clone(),
                        })),
                ),
        );
    if let Some(width) = measure {
        use gpui_kit::base::ElementExt as _;
        square = square.on_prepaint(move |bounds, _, cx: &mut App| {
            let now = f32::from(bounds.size.width);
            if (*width.read(cx) - now).abs() > 0.5 {
                width.update(cx, |w, cx| {
                    *w = now;
                    cx.notify();
                });
            }
        });
    }
    if !cell.tip.is_empty() {
        square = square.tooltip(super::tip(cell.tip.clone()));
    }
    if !none && let Some(select) = select {
        square = square.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, window, cx| select(window, cx));
    }
    square
}

/// Small style helpers that keep the render above readable.
trait MatrixStyle: gpui_kit::Styled + Sized {
    fn when_bg(self, bg: Option<gpui_kit::Hsla>) -> Self {
        match bg {
            Some(bg) => self.bg(bg),
            None => self,
        }
    }
    /// A selected square's border is 2 px, the others' 1 px.
    fn border_width(self, selected: bool) -> Self {
        if selected { self.border_2() } else { self.border_1() }
    }
    /// Row titles sit against the squares (right-aligned); column titles centre over them.
    fn when_end(self, end: bool) -> Self {
        if end { self.justify_end() } else { self.justify_center() }
    }
}

impl<E: gpui_kit::Styled> MatrixStyle for E {}

#[cfg(test)]
mod tests {
    use super::{KeyMatrix, moved};

    #[test]
    fn the_row_height_is_the_grid_plus_the_bar_plus_20() {
        assert!((KeyMatrix::row_height(3) - (34. * 4. + 56. + 20.)).abs() < 0.01);
    }

    #[test]
    fn arrows_stop_at_the_edges_and_home_end_take_the_row() {
        assert_eq!(moved("left", (0, 0), 3, 4), Some((0, 0)));
        assert_eq!(moved("right", (0, 3), 3, 4), Some((0, 3)));
        assert_eq!(moved("down", (2, 1), 3, 4), Some((2, 1)));
        assert_eq!(moved("up", (1, 1), 3, 4), Some((0, 1)));
        assert_eq!(moved("home", (1, 2), 3, 4), Some((1, 0)));
        assert_eq!(moved("end", (1, 0), 3, 4), Some((1, 3)));
        assert_eq!(moved("x", (1, 0), 3, 4), None);
    }
}
