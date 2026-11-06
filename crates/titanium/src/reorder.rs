//! `ReorderRow`: a row of controls (toolbar buttons) the user reorders by dragging one onto another, or with Alt+Left / Alt+Right.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Render, RenderOnce, MouseButton, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use crate::theme::Theme;
use crate::tokens::{Radius, Space, Text};

type ReorderHandler = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;
type DragEndHandler = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;

/// Where a drop puts the dragged item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReorderPlacement {
    /// The item takes the place of the one it is dropped on (the default).
    #[default]
    OnTarget,
    /// The item goes before the one it is dropped on, or at the end when it is dropped on the row but on no item (Radiant's toolbars).
    BeforeTarget,
}

/// What a dragged item carries: the row it came from (so a drop on another row's item is ignored) and its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderDrag {
    pub row: SharedString,
    pub from: usize,
    label: SharedString,
}

/// The text under the pointer while an item is dragged.
struct ReorderGhost(SharedString);

impl Render for ReorderGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        div()
            .px(Space::S2.px())
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(p.accent.hsla())
            .bg(p.card.hsla())
            .child(crate::primitives::text(Text::Caption, self.0.clone()))
    }
}

/// Where a drop on item `over` sends the dragged item `from`: its new index, or `None` when nothing moves (dropped on itself).
pub fn drop_target(from: usize, over: usize) -> Option<usize> {
    (from != over).then_some(over)
}

/// Where a drop of `from` on item `over` sends it under `placement`: its new index once it is taken out, or `None` when nothing moves.
/// `OnTarget` is [`drop_target`]; `BeforeTarget` puts it just before `over`, so a rightward drop lands one place left of `over`.
pub fn placement_target(from: usize, over: usize, placement: ReorderPlacement) -> Option<usize> {
    match placement {
        ReorderPlacement::OnTarget => drop_target(from, over),
        ReorderPlacement::BeforeTarget => {
            let to = if over > from { over - 1 } else { over };
            (to != from).then_some(to)
        }
    }
}

/// Where a drop of `from` on the row but on no item sends it in a row of `len`: the end under `BeforeTarget`, nowhere under `OnTarget`.
pub fn end_target(from: usize, len: usize, placement: ReorderPlacement) -> Option<usize> {
    match placement {
        ReorderPlacement::OnTarget => None,
        ReorderPlacement::BeforeTarget => placement_target(from, len, placement),
    }
}

/// Where Alt+Left (`-1`) or Alt+Right (`1`) sends item `index` of `len`, or `None` at the end of the row.
pub fn step_target(index: usize, step: isize, len: usize) -> Option<usize> {
    let to = index.checked_add_signed(step)?;
    (to < len).then_some(to)
}

/// Moves the item at `from` so it ends at index `to` (the others shift to make room): the move every `on_reorder` handler applies to
/// its own list. Out-of-range indices change nothing.
pub fn apply_reorder<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from >= items.len() || to >= items.len() || from == to {
        return;
    }
    let item = items.remove(from);
    items.insert(to, item);
}

/// A row of controls the user reorders in place. `.placement(ReorderPlacement::BeforeTarget)` drops before the target (Radiant); `.on_drag_end` reports a drag ending, and whether outside the row. Each item is an element (a `ToolButton`) with a name for the drag ghost. A drag starts past
/// GPUI's threshold, from the item that was pressed; the item under the pointer when it is released is the new place. The row only
/// reports (`from`, `to`): the app reorders its own list (see [`apply_reorder`]) and renders the row again.
///
/// # Use when
/// The user arranges a toolbar's buttons (an editable toolbar).
/// # Don't use when
/// Reordering rows of a list or dragging between windows: use `ListRow::drag` with an `ItemDrop`. Reordering tabs: `TabStrip`.
/// # Example
/// ```ignore
/// ReorderRow::new("toolbar-edit")
///     .item("Save", ToolButton::new("save", "Save").icon(Icon::Check))
///     .item("Undo", ToolButton::new("undo", "Undo").icon(Icon::Undo))
///     .on_reorder(|from, to, _, cx| …)
/// ```
#[derive(IntoElement)]
pub struct ReorderRow {
    id: SharedString,
    items: Vec<(SharedString, AnyElement)>,
    on_reorder: Option<ReorderHandler>,
    on_drag_end: Option<DragEndHandler>,
    placement: ReorderPlacement,
}

impl ReorderRow {
    pub fn new(id: impl Into<SharedString>) -> Self {
        ReorderRow { id: id.into(), items: Vec::new(), on_reorder: None, on_drag_end: None, placement: ReorderPlacement::OnTarget }
    }
    /// Where a drop puts the item: on its target's place (default) or before it. See [`ReorderPlacement`].
    pub fn placement(mut self, placement: ReorderPlacement) -> Self {
        self.placement = placement;
        self
    }
    /// Runs once when a drag of one of this row's items ends, with the item's index and whether it was let go outside the row (so the
    /// app can delete it). After a drop that moved the item, `on_reorder` has already run. A row with this handler starts drags even
    /// without `on_reorder`.
    pub fn on_drag_end(mut self, handler: impl Fn(usize, bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_drag_end = Some(Rc::new(handler));
        self
    }
    /// The next item: `label` is its name under the pointer while dragged.
    pub fn item(mut self, label: impl Into<SharedString>, child: impl IntoElement) -> Self {
        self.items.push((label.into(), child.into_any_element()));
        self
    }
    /// Runs with the item's old and new index when the user moves one.
    pub fn on_reorder(mut self, handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_reorder = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ReorderRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (accent, target_bg) = (p.accent.hsla(), p.accent.with_alpha(0.16).hsla());
        let len = self.items.len();
        let mut row = div().id(ElementId::from(self.id.clone())).role(Role::Group).test_support().flex().flex_none().items_center().gap(px(2.));
        let (placement, on_drag_end) = (self.placement, self.on_drag_end.clone());
        // The item being dragged out of this row, from its first move until the button comes up (kept across a re-render mid-drag).
        let dragging = on_drag_end
            .as_ref()
            .map(|_| window.use_keyed_state(ElementId::NamedInteger(self.id.clone(), u64::MAX), cx, |_, _| None::<usize>));
        if let (Some(end), Some(dragging)) = (on_drag_end.clone(), dragging.clone()) {
            let row_id = self.id.clone();
            let moved = dragging.clone();
            row = row.on_drag_move::<ReorderDrag>(move |e, _, cx| {
                let drag = e.drag(cx);
                if drag.row == row_id {
                    let from = drag.from;
                    moved.update(cx, |d, _| *d = Some(from));
                }
            });
            // Let go outside the row (capture phase: before another row's drop takes the drag).
            let (out_end, out_state) = (end.clone(), dragging.clone());
            row = row.on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                if let Some(from) = out_state.update(cx, |d, _| d.take()) {
                    out_end(from, true, window, cx);
                }
            });
            // Let go inside the row but on no item and no drop listener took it.
            let in_state = dragging;
            row = row.on_mouse_up(MouseButton::Left, move |_, window, cx| {
                if let Some(from) = in_state.update(cx, |d, _| d.take()) {
                    end(from, false, window, cx);
                }
            });
        }
        if self.on_reorder.is_some() || on_drag_end.is_some() {
            // A drop on the row but on no item (an item's own drop takes the drag first).
            let (row_id, reorder, end, state) = (self.id.clone(), self.on_reorder.clone(), on_drag_end.clone(), dragging.clone());
            row = row.on_drop(move |drag: &ReorderDrag, window, cx| {
                if drag.row != row_id {
                    return;
                }
                if let Some(state) = &state {
                    state.update(cx, |d, _| *d = None);
                }
                if let (Some(reorder), Some(to)) = (&reorder, end_target(drag.from, len, placement)) {
                    reorder(drag.from, to, window, cx);
                }
                if let Some(end) = &end {
                    end(drag.from, false, window, cx);
                }
            });
        }
        for (i, (label, child)) in self.items.into_iter().enumerate() {
            let mut slot = div()
                .id(ElementId::NamedInteger(self.id.clone(), i as u64))
                .flex_none()
                .rounded(Radius::Sm.px())
                // The border is always there, so a target outline moves nothing.
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .child(child);
            if self.on_reorder.is_some() || on_drag_end.is_some() {
                let row_id = self.id.clone();
                slot = slot.on_drag(ReorderDrag { row: row_id.clone(), from: i, label: label.clone() }, |drag, _, _, cx| {
                    cx.new(|_| ReorderGhost(drag.label.clone()))
                });
                let over_row = row_id.clone();
                slot = slot.drag_over::<ReorderDrag>(move |style, drag, _, _| {
                    if drag.row == over_row && placement_target(drag.from, i, placement).is_some() {
                        style.bg(target_bg).border_color(accent)
                    } else {
                        style
                    }
                });
                let (reorder, end, state) = (self.on_reorder.clone(), on_drag_end.clone(), dragging.clone());
                slot = slot.on_drop(move |drag: &ReorderDrag, window, cx| {
                    if drag.row != row_id {
                        return;
                    }
                    if let Some(state) = &state {
                        state.update(cx, |d, _| *d = None);
                    }
                    if let (Some(reorder), Some(to)) = (&reorder, placement_target(drag.from, i, placement)) {
                        reorder(drag.from, to, window, cx);
                    }
                    if let Some(end) = &end {
                        end(drag.from, false, window, cx);
                    }
                });
            }
            if let Some(handler) = self.on_reorder.clone() {
                // A focused control inside (the button) bubbles its key presses here.
                slot = slot.on_key_down(move |event, window, cx| {
                    if !event.keystroke.modifiers.alt {
                        return;
                    }
                    let step = match event.keystroke.key.as_str() {
                        "left" => -1,
                        "right" => 1,
                        _ => return,
                    };
                    if let Some(to) = step_target(i, step, len) {
                        cx.stop_propagation();
                        handler(i, to, window, cx);
                    }
                });
            }
            row = row.child(slot);
        }
        row
    }
}

/// A toolbar of icon buttons that reorder, with the last move shown so Chase can check it.
struct ReorderDemo {
    items: Vec<(&'static str, crate::icon::Icon)>,
    last: SharedString,
    /// The Radiant toolbar rules: drop before the item under the pointer, and a drag let go outside the row deletes the item.
    radiant: bool,
}

impl Render for ReorderDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::titlebar_parts::ToolButton;
        let me = cx.entity();
        let mut row = ReorderRow::new("toolbar-edit").on_reorder(move |from, to, _, cx| {
            me.update(cx, |d, cx| {
                apply_reorder(&mut d.items, from, to);
                d.last = format!("moved {from} to {to}").into();
                cx.notify();
            });
        });
        if self.radiant {
            let me = cx.entity();
            row = row.placement(ReorderPlacement::BeforeTarget).on_drag_end(move |from, outside, _, cx| {
                me.update(cx, |d, cx| {
                    if outside && from < d.items.len() {
                        d.items.remove(from);
                    }
                    d.last = format!("drag of {from} ended {}", if outside { "outside" } else { "inside" }).into();
                    cx.notify();
                });
            });
        }
        for (name, icon) in &self.items {
            row = row.item(*name, ToolButton::new(*name, *name).icon(*icon));
        }
        crate::primitives::vstack().gap(Space::S2).child(row).child(crate::primitives::text(Text::Caption, self.last.clone()))
    }
}

pub fn stories() -> crate::story::Stories {
    use crate::icon::Icon;
    fn items() -> Vec<(&'static str, Icon)> {
        vec![("Check", Icon::Check), ("Undo", Icon::Undo), ("Redo", Icon::Redo), ("Search", Icon::Search), ("Build", Icon::Build)]
    }
    vec![
        crate::story::Story {
            name: "reorder-row/toolbar",
            render: |window, cx| {
                window
                    .use_keyed_state("reorder-demo", cx, |_, _| ReorderDemo { items: items(), last: "No move yet".into(), radiant: false })
                    .into_any_element()
            },
        },
        crate::story::Story {
            name: "reorder-row/insert-before",
            render: |window, cx| {
                window
                    .use_keyed_state("reorder-demo-radiant", cx, |_, _| ReorderDemo { items: items(), last: "No move yet".into(), radiant: true })
                    .into_any_element()
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_on_another_item_moves_to_its_index_and_on_itself_does_nothing() {
        assert_eq!(drop_target(0, 3), Some(3));
        assert_eq!(drop_target(4, 1), Some(1));
        assert_eq!(drop_target(2, 2), None);
    }

    #[test]
    fn on_target_placement_is_the_old_rule() {
        for (from, over) in [(0, 3), (4, 1), (2, 2), (0, 1)] {
            assert_eq!(placement_target(from, over, ReorderPlacement::OnTarget), drop_target(from, over));
        }
        assert_eq!(ReorderPlacement::default(), ReorderPlacement::OnTarget);
    }

    #[test]
    fn before_target_lands_one_left_of_the_target_when_moving_right() {
        // Row a b c d e: dragging `a` (0) onto `d` (3) puts it before d: b c a d e, so index 2.
        assert_eq!(placement_target(0, 3, ReorderPlacement::BeforeTarget), Some(2));
        // Leftward: `e` (4) onto `b` (1): a e b c d, index 1.
        assert_eq!(placement_target(4, 1, ReorderPlacement::BeforeTarget), Some(1));
        // Before itself, or before its right neighbour, is where it already is.
        assert_eq!(placement_target(2, 2, ReorderPlacement::BeforeTarget), None);
        assert_eq!(placement_target(2, 3, ReorderPlacement::BeforeTarget), None);
        // Dropped just before the next one over but one further: moves one place.
        assert_eq!(placement_target(2, 4, ReorderPlacement::BeforeTarget), Some(3));
    }

    #[test]
    fn before_target_applied_to_a_list_matches_radiants_insert_then_remove() {
        let mut v = vec!['a', 'b', 'c', 'd', 'e'];
        let to = placement_target(0, 3, ReorderPlacement::BeforeTarget).unwrap_or(0);
        apply_reorder(&mut v, 0, to);
        assert_eq!(v, ['b', 'c', 'a', 'd', 'e']);
        let to = placement_target(4, 1, ReorderPlacement::BeforeTarget).unwrap_or(4);
        apply_reorder(&mut v, 4, to);
        assert_eq!(v, ['b', 'e', 'c', 'a', 'd']);
    }

    #[test]
    fn a_drop_on_the_row_but_on_no_item_goes_to_the_end_only_before_target() {
        assert_eq!(end_target(0, 5, ReorderPlacement::BeforeTarget), Some(4));
        assert_eq!(end_target(2, 5, ReorderPlacement::BeforeTarget), Some(4));
        assert_eq!(end_target(4, 5, ReorderPlacement::BeforeTarget), None);
        assert_eq!(end_target(0, 5, ReorderPlacement::OnTarget), None);
    }

    #[test]
    fn alt_arrows_stop_at_the_ends() {
        assert_eq!(step_target(0, -1, 4), None);
        assert_eq!(step_target(0, 1, 4), Some(1));
        assert_eq!(step_target(3, 1, 4), None);
        assert_eq!(step_target(3, -1, 4), Some(2));
        assert_eq!(step_target(0, 1, 1), None);
    }

    #[test]
    fn a_move_forward_and_back_shifts_the_others() {
        let mut v = vec!['a', 'b', 'c', 'd'];
        apply_reorder(&mut v, 0, 2);
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        apply_reorder(&mut v, 3, 0);
        assert_eq!(v, ['d', 'b', 'c', 'a']);
        apply_reorder(&mut v, 1, 2);
        assert_eq!(v, ['d', 'c', 'b', 'a']);
    }

    #[test]
    fn a_bad_index_changes_nothing() {
        let mut v = vec![1, 2, 3];
        apply_reorder(&mut v, 3, 0);
        apply_reorder(&mut v, 0, 3);
        apply_reorder(&mut v, 1, 1);
        assert_eq!(v, [1, 2, 3]);
    }
}
