//! `ReorderRow`: a row of controls (toolbar buttons) the user reorders by dragging one onto another, or with Alt+Left / Alt+Right.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Render, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use crate::theme::Theme;
use crate::tokens::{Radius, Space, Text};

type ReorderHandler = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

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

/// A row of controls the user reorders in place. Each item is an element (a `ToolButton`) with a name for the drag ghost. A drag starts past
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
}

impl ReorderRow {
    pub fn new(id: impl Into<SharedString>) -> Self {
        ReorderRow { id: id.into(), items: Vec::new(), on_reorder: None }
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (accent, target_bg) = (p.accent.hsla(), p.accent.with_alpha(0.16).hsla());
        let len = self.items.len();
        let mut row = div().id(ElementId::from(self.id.clone())).role(Role::Group).test_support().flex().flex_none().items_center().gap(px(2.));
        for (i, (label, child)) in self.items.into_iter().enumerate() {
            let mut slot = div()
                .id(ElementId::NamedInteger(self.id.clone(), i as u64))
                .flex_none()
                .rounded(Radius::Sm.px())
                // The border is always there, so a target outline moves nothing.
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .child(child);
            if let Some(handler) = self.on_reorder.clone() {
                let row_id = self.id.clone();
                slot = slot.on_drag(ReorderDrag { row: row_id.clone(), from: i, label: label.clone() }, |drag, _, _, cx| {
                    cx.new(|_| ReorderGhost(drag.label.clone()))
                });
                let over_row = row_id.clone();
                slot = slot.drag_over::<ReorderDrag>(move |style, drag, _, _| {
                    if drag.row == over_row && drop_target(drag.from, i).is_some() { style.bg(target_bg).border_color(accent) } else { style }
                });
                let drop = handler.clone();
                slot = slot.on_drop(move |drag: &ReorderDrag, window, cx| {
                    if drag.row == row_id
                        && let Some(to) = drop_target(drag.from, i)
                    {
                        drop(drag.from, to, window, cx);
                    }
                });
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
        for (name, icon) in &self.items {
            row = row.item(*name, ToolButton::new(*name, *name).icon(*icon));
        }
        crate::primitives::vstack().gap(Space::S2).child(row).child(crate::primitives::text(Text::Caption, self.last.clone()))
    }
}

pub fn stories() -> crate::story::Stories {
    use crate::icon::Icon;
    vec![crate::story::Story {
        name: "reorder-row/toolbar",
        render: |window, cx| {
            window
                .use_keyed_state("reorder-demo", cx, |_, _| ReorderDemo {
                    items: vec![("Check", Icon::Check), ("Undo", Icon::Undo), ("Redo", Icon::Redo), ("Search", Icon::Search), ("Build", Icon::Build)],
                    last: "No move yet".into(),
                })
                .into_any_element()
        },
    }]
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
