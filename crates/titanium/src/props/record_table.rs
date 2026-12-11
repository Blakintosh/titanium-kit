//! `RecordTable`: a short table of records edited inside a form row (an extension's `wtKick#` list).

use std::rc::Rc;

use gpui_kit::base::actions::{SelectDown, SelectUp};
use gpui_kit::base::input::{Copy, Enter, Escape, MoveDown, MoveUp, Paste};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, px,
};

use crate::button::{Button, ButtonKind};
use crate::hscroll::{HScroll, HScrollBar};
use crate::icon::Icon;
use crate::theme::Theme;
use crate::tokens::{ControlSize, Radius, Text};

/// The row-number column's width.
pub const NUMBER_WIDTH: f32 = 28.;
/// The ⚠ ↑ ↓ ✕ strip's width: the ⚠ slot and three buttons.
pub const STRIP_WIDTH: f32 = 20. + 3. * 24.;
pub const ROW_HEIGHT: f32 = 28.;
pub const HEADER_HEIGHT: f32 = 20.;
pub const FOOTER_HEIGHT: f32 = 26.;

/// One column: its title (trimmed in the header, whole in the tooltip with what it stores) and its width in px.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordColumn {
    pub title: SharedString,
    pub tip: SharedString,
    pub width: f32,
}

/// One row as the app has it: a cell element per column (its own editor), its problems, and how it is marked.
pub struct RecordRow {
    pub cells: Vec<AnyElement>,
    /// Every problem of the row, one per line (the ⚠'s tooltip).
    pub problem: Option<SharedString>,
    /// Marked by Shift+↑↓ (for copy and paste).
    pub marked: bool,
    /// The keyboard is in the row: its ↑ ↓ ✕ show without a hover.
    pub active: bool,
    /// Whether the editors show values the asset inherits (dimmed).
    pub inherited: bool,
}

/// A key the table gives the app, with the row and column the keyboard was in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKey {
    /// ↑ / ↓: the same column of the row above or below.
    Up,
    Down,
    /// Shift+↑ / Shift+↓: mark rows from the anchor.
    MarkUp,
    MarkDown,
    /// Alt+↑ / Alt+↓: move the row.
    MoveUp,
    MoveDown,
    /// Alt+Delete: remove the row.
    Remove,
    /// Ctrl+Enter: a copy of the row below it.
    InsertBelow,
    /// Ctrl+C: copy the marked rows (or this one) when the field has no text selected.
    Copy,
    /// Ctrl+V: paste rows from here down.
    Paste,
    /// Esc: drop typing, then the marks.
    Escape,
}

/// A press on the table's own buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordAction {
    Up(usize),
    Down(usize),
    Remove(usize),
    /// + Add row.
    Add,
}

type OnKey = Rc<dyn Fn(RecordKey, usize, usize, &mut Window, &mut App) -> bool>;
type OnAction = Rc<dyn Fn(RecordAction, &mut Window, &mut App)>;
type OnPress = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;

/// A table of records in a form row: a header of column titles, a numbered line per record with its cells (the app's
/// editors), and + Add row under them. The row numbers and the ⚠ ↑ ↓ ✕ strip stay put while cells wider than the
/// row scroll sideways (Shift+wheel, a sideways wheel, or the bar beside + Add row). ↑ ↓ ✕ show on the hovered row
/// and the row the keyboard is in; they aren't tab stops and act on press.
///
/// Keys (given to the app with the row and column, see [`RecordKey`]): ↑/↓ walk a column, Shift+↑/↓ mark rows,
/// Alt+↑/↓ move a row, Alt+Delete removes it, Ctrl+Enter adds a copy below, Ctrl+C/V copy and paste rows, Esc. The
/// app returns whether it used the key; one it doesn't goes on to the cell's editor or the form.
///
/// # Use when
/// A property that is a list of records with columns (weapon-tech's kick patterns).
/// # Don't use when
/// Many assets by many properties: use `DataGrid`. A list of single values: use `LineListEditor`.
/// # Example
/// ```ignore
/// RecordTable::new("kicks", "Kick patterns", &self.scroll, columns, rows)
///     .empty("No rows. Add row adds the first.")
///     .add_tip(Ok("Add a row".into()))
///     .on_key(…).on_action(…)
/// ```
#[derive(IntoElement)]
pub struct RecordTable {
    id: ElementId,
    label: SharedString,
    scroll: HScroll,
    columns: Vec<RecordColumn>,
    rows: Vec<RecordRow>,
    empty: SharedString,
    add: Result<SharedString, SharedString>,
    focus_add: bool,
    on_key: Option<OnKey>,
    on_action: Option<OnAction>,
    on_press: Option<OnPress>,
}

impl RecordTable {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        scroll: &HScroll,
        columns: Vec<RecordColumn>,
        rows: Vec<RecordRow>,
    ) -> Self {
        RecordTable {
            id: id.into(),
            label: label.into(),
            scroll: scroll.clone(),
            columns,
            rows,
            empty: SharedString::default(),
            add: Ok(SharedString::default()),
            focus_add: false,
            on_key: None,
            on_action: None,
            on_press: None,
        }
    }

    /// What the table says on the line its first row will take, while it has none.
    pub fn empty(mut self, message: impl Into<SharedString>) -> Self {
        self.empty = message.into();
        self
    }

    /// + Add row's tooltip, or (as `Err`) why it is disabled.
    pub fn add_tip(mut self, tip: Result<SharedString, SharedString>) -> Self {
        self.add = tip;
        self
    }

    /// The keyboard goes to + Add row when the table is drawn with this true (the last row was removed).
    pub fn focus_add(mut self, now: bool) -> Self {
        self.focus_add = now;
        self
    }

    pub fn on_key(mut self, handler: impl Fn(RecordKey, usize, usize, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_key = Some(Rc::new(handler));
        self
    }

    pub fn on_action(mut self, handler: impl Fn(RecordAction, &mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    /// A press in row `r`'s cells, with whether Shift was held (a plain press clears the marks).
    pub fn on_press(mut self, handler: impl Fn(usize, bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    /// The height the table takes for `rows` rows (header, rows or the empty line, + Add row).
    pub fn height(rows: usize) -> f32 {
        HEADER_HEIGHT + rows.max(1) as f32 * ROW_HEIGHT + FOOTER_HEIGHT
    }
}

/// A raw key press the table answers when no editor turned it into an action first.
pub(crate) fn key_of(event: &KeyDownEvent) -> Option<RecordKey> {
    let k = &event.keystroke;
    let m = &k.modifiers;
    let plain = !m.control && !m.alt && !m.shift && !m.platform;
    match k.key.as_str() {
        "up" if plain => Some(RecordKey::Up),
        "down" if plain => Some(RecordKey::Down),
        "up" if m.shift && !m.control && !m.alt => Some(RecordKey::MarkUp),
        "down" if m.shift && !m.control && !m.alt => Some(RecordKey::MarkDown),
        "up" if m.alt && !m.control && !m.shift => Some(RecordKey::MoveUp),
        "down" if m.alt && !m.control && !m.shift => Some(RecordKey::MoveDown),
        "delete" if m.alt && !m.control && !m.shift => Some(RecordKey::Remove),
        "enter" if m.control && !m.alt && !m.shift => Some(RecordKey::InsertBelow),
        "c" if m.control && !m.alt && !m.shift => Some(RecordKey::Copy),
        "v" if m.control && !m.alt && !m.shift => Some(RecordKey::Paste),
        "escape" if plain => Some(RecordKey::Escape),
        _ => None,
    }
}

/// The ↑ ↓ ✕ glyph buttons: not tab stops, they act on press (so a second press on ✕ takes the row that moved up).
fn strip_button(
    id: (&'static str, usize),
    icon: Icon,
    label: &'static str,
    enabled: bool,
    act: Option<impl Fn(&mut Window, &mut App) + 'static>,
    cx: &App,
) -> impl IntoElement {
    let p = Theme::get(cx).palette;
    let mut b = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .test_support()
        .flex_none()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(Radius::Xs.px())
        .text_color(if enabled { p.muted.hsla() } else { p.subtle.with_alpha(0.5).hsla() })
        .child(icon.xsmall())
        .tooltip(super::tip(label));
    if enabled && let Some(act) = act {
        let hover = p.hover.hsla();
        b = b.cursor_pointer().hover(move |s| s.bg(hover)).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            act(window, cx);
        });
    }
    b
}

impl RenderOnce for RecordTable {
    #[allow(clippy::too_many_lines, reason = "one table: header, rows, footer")]
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let scroll = self.scroll.clone();
        let widths: Vec<f32> = self.columns.iter().map(|c| c.width).collect();
        let content: f32 = widths.iter().sum();
        let offset = scroll.offset();
        let (cap, cap_line, _, ui) = Text::Caption.metrics();
        let (mono, mono_line, _, mono_face) = Text::MonoSmall.metrics();
        let id_text: SharedString = format!("{:?}", self.id).into();

        // The sideways part of a line: everything at its width, shifted by the offset, clipped by its pane.
        let pane = |cells: Vec<AnyElement>| {
            let mut inner = div().flex().flex_row().flex_none().h_full().ml(px(-offset));
            for (cell, w) in cells.into_iter().zip(&widths) {
                inner = inner.child(div().flex_none().w(px(*w)).h_full().pr(px(4.)).flex().items_center().min_w_0().child(cell));
            }
            div().relative().flex_1().min_w_0().h_full().overflow_hidden().child(inner)
        };

        let titles: Vec<AnyElement> = self
            .columns
            .iter()
            .enumerate()
            .map(|(c, col)| {
                div()
                    .id(("title", c))
                    .w_full()
                    .truncate()
                    .text_size(cap)
                    .line_height(cap_line)
                    .font_family(ui.family())
                    .text_color(p.subtle.hsla())
                    .tooltip(super::tip(col.tip.clone()))
                    .child(col.title.clone())
                    .into_any_element()
            })
            .collect();
        let header = div()
            .flex()
            .flex_row()
            .h(px(HEADER_HEIGHT))
            .child(div().flex_none().w(px(NUMBER_WIDTH)))
            .child(pane(titles).child(crate::hscroll::measure(scroll.clone(), content)))
            .child(div().flex_none().w(px(STRIP_WIDTH)));

        let mut body = div().flex().flex_col();
        if self.rows.is_empty() {
            body = body.child(
                div()
                    .h(px(ROW_HEIGHT))
                    .pl(px(NUMBER_WIDTH))
                    .flex()
                    .items_center()
                    .text_size(cap)
                    .line_height(cap_line)
                    .font_family(ui.family())
                    .text_color(p.subtle.hsla())
                    .child(self.empty.clone()),
            );
        }
        let count = self.rows.len();
        let marked_bg = p.accent.with_alpha(0.16).hsla();
        for (r, row) in self.rows.into_iter().enumerate() {
            let group: SharedString = format!("{id_text}-row-{r}").into();
            let mut cells = Vec::with_capacity(row.cells.len());
            for (c, cell) in row.cells.into_iter().enumerate() {
                let key = self.on_key.clone();
                let name = self.columns.get(c).map_or_else(SharedString::default, |col| format!("{} row {}", col.title, r + 1).into());
                let mut wrap = div()
                    .id(("cell", r * 1000 + c))
                    .role(Role::Cell)
                    .aria_label(name)
                    .test_support()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center();
                if let Some(key) = key {
                    // Keys an editor turns into its own actions: seen first, so the table decides (copying rows
                    // rather than nothing, a copy below rather than a commit).
                    let (k1, k2, k3) = (key.clone(), key.clone(), key.clone());
                    wrap = wrap
                        .capture_action(move |_: &Copy, window, cx| {
                            if k1(RecordKey::Copy, r, c, window, cx) {
                                cx.stop_propagation();
                            }
                        })
                        .capture_action(move |_: &Paste, window, cx| {
                            if k2(RecordKey::Paste, r, c, window, cx) {
                                cx.stop_propagation();
                            }
                        })
                        .capture_action(move |enter: &Enter, window, cx| {
                            if enter.secondary && k3(RecordKey::InsertBelow, r, c, window, cx) {
                                cx.stop_propagation();
                            }
                        });
                    // What an editor leaves alone comes back as these: the table walks and marks with them.
                    let (k4, k5, k6, k7, k8, k9) = (key.clone(), key.clone(), key.clone(), key.clone(), key.clone(), key.clone());
                    wrap = wrap
                        .on_action(move |_: &MoveUp, window, cx| {
                            if !k4(RecordKey::Up, r, c, window, cx) {
                                cx.propagate();
                            }
                        })
                        .on_action(move |_: &MoveDown, window, cx| {
                            if !k5(RecordKey::Down, r, c, window, cx) {
                                cx.propagate();
                            }
                        })
                        .on_action(move |_: &SelectUp, window, cx| {
                            if !k6(RecordKey::MarkUp, r, c, window, cx) {
                                cx.propagate();
                            }
                        })
                        .on_action(move |_: &SelectDown, window, cx| {
                            if !k7(RecordKey::MarkDown, r, c, window, cx) {
                                cx.propagate();
                            }
                        })
                        .on_action(move |_: &Escape, window, cx| {
                            if !k8(RecordKey::Escape, r, c, window, cx) {
                                cx.propagate();
                            }
                        })
                        .on_key_down(move |event, window, cx| {
                            if let Some(k) = key_of(event)
                                && k9(k, r, c, window, cx)
                            {
                                cx.stop_propagation();
                            }
                        });
                }
                if let Some(press) = self.on_press.clone() {
                    wrap = wrap.capture_any_mouse_down(move |event: &MouseDownEvent, window, cx| {
                        if event.button == MouseButton::Left {
                            press(r, event.modifiers.shift, window, cx);
                        }
                    });
                }
                cells.push(wrap.child(cell).into_any_element());
            }
            let number = div()
                .flex_none()
                .w(px(NUMBER_WIDTH))
                .pr(px(6.))
                .flex()
                .justify_end()
                .text_size(mono)
                .line_height(mono_line)
                .font_family(mono_face.family())
                .text_color(p.subtle.hsla())
                .child(SharedString::from((r + 1).to_string()));
            let warn = div().flex_none().w(px(20.)).flex().items_center().justify_center().children(row.problem.map(|tip| {
                div().id(("warn", r)).text_color(p.danger.hsla()).child(Icon::Warning.xsmall()).tooltip(super::tip(tip))
            }));
            let act = |a: RecordAction| {
                self.on_action.clone().map(|h| move |window: &mut Window, cx: &mut App| h(a, window, cx))
            };
            let buttons = div()
                .flex()
                .flex_row()
                .when_hidden(!row.active, group.clone())
                .child(strip_button(("up", r), Icon::ArrowUp, "Move up (Alt+↑)", r > 0, act(RecordAction::Up(r)), cx))
                .child(strip_button(("down", r), Icon::ArrowDown, "Move down (Alt+↓)", r + 1 < count, act(RecordAction::Down(r)), cx))
                .child(strip_button(("remove", r), Icon::Close, "Remove row (Alt+Delete)", true, act(RecordAction::Remove(r)), cx));
            let mut line = div()
                .id(("row", r))
                .group(group)
                .role(Role::Row)
                .aria_label(SharedString::from(format!("Row {}", r + 1)))
                .test_support()
                .flex()
                .flex_row()
                .items_center()
                .h(px(ROW_HEIGHT))
                .rounded(Radius::Xs.px())
                .child(number)
                .child(pane(cells))
                .child(div().flex_none().w(px(STRIP_WIDTH)).flex().flex_row().items_center().child(warn).child(buttons));
            if row.marked {
                line = line.bg(marked_bg);
            }
            if row.inherited {
                line = line.opacity(0.7);
            }
            // The row is already its strip buttons' group; the quiet editors in its cells answer the property-row group.
            body = body.child(div().group(super::ROW_GROUP).child(line));
        }

        let mut add = Button::new(("add-row", 0usize), "Add row")
            .icon(Icon::Plus)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Compact)
            .focus_now(self.focus_add);
        add = match self.add {
            Ok(tip) => {
                let h = self.on_action.clone();
                let mut b = add.tooltip(tip);
                if let Some(h) = h {
                    b = b.on_click(move |_, window, cx| h(RecordAction::Add, window, cx));
                }
                b
            }
            Err(reason) => add.disabled(reason),
        };
        let paste_key = self.on_key.clone();
        let footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .h(px(FOOTER_HEIGHT))
            .pl(px(NUMBER_WIDTH - 6.))
            .child(div().flex_none().on_key_down(move |event, window, cx| {
                // Ctrl+V on + Add row appends the pasted rows.
                if key_of(event) == Some(RecordKey::Paste)
                    && let Some(k) = &paste_key
                    && k(RecordKey::Paste, count, 0, window, cx)
                {
                    cx.stop_propagation();
                }
            }).child(add))
            .child(HScrollBar::new(format!("{id_text}-hscroll"), &scroll))
            .child(div().flex_none().w(px(STRIP_WIDTH)));

        div()
            .id(self.id)
            .role(Role::Table)
            .aria_label(self.label)
            .test_support()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .child(footer)
            .child(crate::hscroll::wheel_catcher(scroll))
    }
}

trait WhenHidden: gpui_kit::InteractiveElement + gpui_kit::Styled + Sized {
    /// Hidden until the row is hovered, unless `hidden` is false (the keyboard is in the row). Keeps its space.
    fn when_hidden(self, hidden: bool, group: SharedString) -> Self {
        if hidden { self.invisible().group_hover(group, |s| s.visible()) } else { self }
    }
}

impl<E: gpui_kit::InteractiveElement + gpui_kit::Styled> WhenHidden for E {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_height_holds_one_line_for_an_empty_table() {
        assert!((RecordTable::height(0) - (20. + 28. + 26.)).abs() < 0.01);
        assert!((RecordTable::height(3) - (20. + 3. * 28. + 26.)).abs() < 0.01);
    }
}
