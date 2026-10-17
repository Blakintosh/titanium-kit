//! L3 `FlowList`: a virtualised list whose rows have their own heights (a form whose rows are one line, a section
//! heading, or a list editor eight lines tall).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ListAlignment, ListOffset, ListState, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, list, px,
};

use crate::theme::Theme;
use crate::tokens::Text;

/// What a [`FlowList`] keeps between frames: how many rows it has, the heights it has measured and where it is
/// scrolled. The view that owns the list holds one and tells it when its rows change.
#[derive(Clone)]
pub struct FlowListState(ListState, Rc<RefCell<BTreeMap<usize, f32>>>);

impl std::fmt::Debug for FlowListState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlowListState").field("rows", &self.0.item_count()).finish()
    }
}

impl FlowListState {
    /// A list of `count` rows. Rows not yet measured count as [`Self::ROW_HINT`] px (for the scroll bar, and for
    /// scrolling to a row) until they've been drawn.
    pub fn new(count: usize) -> Self {
        FlowListState(
            ListState::new(count, ListAlignment::Top, px(320.)).with_uniform_item_height(px(Self::ROW_HINT)),
            Rc::default(),
        )
    }

    /// What a row not yet drawn is taken to measure: one form row.
    pub const ROW_HINT: f32 = 32.;

    /// The rows are different now (another view, a filter): `count` of them, scrolled to the top.
    pub fn reset(&self, count: usize) {
        self.0.reset_with_uniform_height(count, px(Self::ROW_HINT));
        self.1.borrow_mut().clear();
    }

    /// The rows are the same ones but some may have changed height (a list grew a line): measure them again,
    /// keeping the scroll position.
    pub fn remeasure(&self) {
        self.0.remeasure();
    }

    /// Rows `start..end` were replaced by `count` new ones; the rest keep their measured heights.
    pub fn splice(&self, start: usize, end: usize, count: usize) {
        self.0.splice(start..end, count);
        let shifted = shift_hints(&self.1.borrow(), start, end, count);
        *self.1.borrow_mut() = shifted;
        // New rows get the hint too (rows already drawn keep their heights), so scrolling to one lands.
        let _hinted = self.0.clone().with_uniform_item_height(px(Self::ROW_HINT));
    }

    /// Row `row` is expected to be `height` px tall (a record table, a key matrix), until it is drawn: the scroll bar
    /// and a jump to a row below it then count its real height rather than one form row's. Idempotent: telling it
    /// the same height again does nothing, so it can be said on every frame.
    pub fn hint_height(&self, row: usize, height: f32) {
        if row >= self.0.item_count() || self.1.borrow().get(&row).is_some_and(|h| (h - height).abs() < 0.5) {
            return;
        }
        self.1.borrow_mut().insert(row, height);
        // A row spliced in has no hint yet, so the uniform pass reaches only it.
        self.0.splice(row..row + 1, 1);
        let _hinted = self.0.clone().with_uniform_item_height(px(height));
    }

    /// The height `row` was hinted at, if it was.
    pub fn hinted(&self, row: usize) -> Option<f32> {
        self.1.borrow().get(&row).copied()
    }

    pub fn row_count(&self) -> usize {
        self.0.item_count()
    }

    /// Scrolls so `row` is the first row shown (a section picked in the rail).
    pub fn scroll_to_top_of(&self, row: usize) {
        self.0.scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.) });
    }

    /// Scrolls just enough to bring `row` into view (the keyboard moved to it).
    pub fn reveal(&self, row: usize) {
        self.0.scroll_to_reveal_item(row);
    }

    /// The first row at least partly in view.
    pub fn first_visible(&self) -> usize {
        self.0.logical_scroll_top().item_ix
    }
}

/// The hints after rows `start..end` were replaced by `count`: those inside are gone, those after move with their rows.
fn shift_hints(hints: &BTreeMap<usize, f32>, start: usize, end: usize, count: usize) -> BTreeMap<usize, f32> {
    hints
        .iter()
        .filter(|&(&row, _)| row < start || row >= end)
        .map(|(&row, &h)| (if row >= end { row - (end - start) + count } else { row }, h))
        .collect()
}

type RowBuilder = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

/// A virtualised list of rows of any height: only the rows in view (and a little either side) are built, so a form
/// of 1,300 rows costs what its visible rows cost. Rows are built by index, one at a time, as they come into view.
///
/// # Use when
/// A long list whose rows aren't all one height: the asset editor's form (headings, property rows, list editors).
/// # Don't use when
/// Every row is the same height: use `VirtualList`, which needs no state. A tree: use `TreeTable`.
/// # Example
/// ```ignore
/// FlowList::new("form", "Properties", &self.rows_state, move |i, window, cx| row(i, window, cx))
/// ```
#[derive(IntoElement)]
pub struct FlowList {
    id: ElementId,
    label: SharedString,
    state: FlowListState,
    rows: RowBuilder,
    empty: Option<SharedString>,
}

impl FlowList {
    /// `label` names the list for accessibility and Chase ("Properties").
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        state: &FlowListState,
        rows: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        FlowList { id: id.into(), label: label.into(), state: state.clone(), rows: Rc::new(rows), empty: None }
    }

    /// What the list says when it has no rows: one plain sentence, centred.
    pub fn empty(mut self, message: impl Into<SharedString>) -> Self {
        self.empty = Some(message.into());
        self
    }
}

impl RenderOnce for FlowList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let frame = div()
            .id(self.id)
            .role(Role::List)
            .aria_label(self.label)
            .test_support()
            .relative()
            .size_full()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden();
        if self.state.row_count() == 0 {
            let (size, line, _, face) = Text::Body.metrics();
            return frame
                .items_center()
                .justify_center()
                .px(px(24.))
                .text_size(size)
                .line_height(line)
                .font_family(face.family())
                .text_color(p.subtle.hsla())
                .children(self.empty)
                .into_any_element();
        }
        let rows = self.rows;
        frame
            .child(list(self.state.0.clone(), move |i, window, cx| div().w_full().child(rows(i, window, cx)).into_any_element()).size_full())
            .child(Scrollbar::vertical(&self.state.0).mode(ScrollbarMode::Always))
            .into_any_element()
    }
}

pub fn stories() -> crate::story::Stories {
    use crate::primitives::{text, vstack};
    use crate::story::Story;
    use crate::theme::Fg;
    use crate::tokens::Space;

    vec![Story {
        name: "list/flow-2k",
        render: |window, cx| {
            let state = window.use_keyed_state("flow-2k", cx, |_, _| FlowListState::new(2_000)).read(cx).clone();
            crate::primitives::panel(crate::theme::Surface::Card)
                .fill()
                .child(FlowList::new("rows", "Rows", &state, |i, _, _| {
                    // Every tenth row is a heading, every seventh a tall one: heights vary down the list.
                    if i % 10 == 0 {
                        vstack().pad_x(Space::S3).pad_y(Space::S2).child(text(Text::BodyStrong, format!("Section {}", i / 10))).into_any_element()
                    } else if i % 7 == 0 {
                        vstack()
                            .pad_x(Space::S3)
                            .pad_y(Space::S1)
                            .children((0..4).map(|l| text(Text::Mono, format!("line {l} of row {i}")).fg(Fg::Muted)))
                            .into_any_element()
                    } else {
                        vstack().pad_x(Space::S3).pad_y(Space::S1_5).child(text(Text::Body, format!("Row {i}"))).into_any_element()
                    }
                }))
                .into_any_element()
        },
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hint_is_kept_until_the_list_is_reset_and_follows_a_splice() {
        let state = FlowListState::new(10);
        state.hint_height(4, 754.);
        assert_eq!(state.hinted(4), Some(754.));
        state.splice(0, 1, 3);
        assert_eq!(state.hinted(6), Some(754.));
        assert_eq!(state.row_count(), 12);
        state.reset(5);
        assert_eq!(state.hinted(6), None);
    }

    #[test]
    fn hints_move_with_their_rows_and_go_with_replaced_ones() {
        let hints = BTreeMap::from([(2, 754.), (5, 200.)]);
        // Two rows before row 2 are replaced by three: both hinted rows move down one.
        let got = shift_hints(&hints, 0, 2, 3);
        assert_eq!(got, BTreeMap::from([(3, 754.), (6, 200.)]));
        // Row 2 itself replaced: its hint goes.
        assert_eq!(shift_hints(&hints, 2, 3, 1), BTreeMap::from([(5, 200.)]));
        // Rows after the hints leave them be.
        assert_eq!(shift_hints(&hints, 8, 9, 0), hints);
    }
}
