//! `DockView`: draws a [`DockTree`] and reports what the user did to it as [`DockEvent`]s. Tabs drag between areas
//! (tabs of the area, beside it, along an edge of the dock) and out of the dock to float; splitters between the
//! children of a split resize them. The view changes nothing itself: the app applies each event to its tree
//! (`DockTree::apply`), saves it if it likes, and redraws.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, DragMoveEvent, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, Pixels, Render, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window,
    div, px,
};

use crate::dock::{AreaId, Axis, DockEvent, DockNode, DockTree, DropTarget, PaneId, Rect, Side, Split, target_at};
use crate::tabs::{Tab, TabDrag, TabEvent, TabStrip};
use crate::primitives::{hstack, text, vstack};
use crate::story::{Stories, Story};
use crate::theme::{Fg, Theme};
use crate::tokens::{Radius, Space, Text};

/// The room a splitter takes between two children, and the strip either side of its line that catches the pointer.
const HANDLE: f32 = 8.;
/// No child is squeezed below this many px by a splitter.
pub const MIN_PANE: f32 = 64.;

type Emit = Rc<dyn Fn(DockEvent, &mut Window, &mut App)>;
type TabOf = Rc<dyn Fn(&PaneId) -> Tab>;
type BodyOf = Rc<dyn Fn(&PaneId, &mut Window, &mut App) -> AnyElement>;

/// What the view remembers between frames: where things were drawn, and what a drag in progress would do.
#[derive(Default)]
struct DockUi {
    root: Rect,
    areas: HashMap<AreaId, Rect>,
    /// The room each split has along its axis, by path.
    extents: HashMap<Vec<usize>, f32>,
    hover: Option<DropTarget>,
    /// The pane being dragged, from the first move until the button is released.
    dragging: Option<PaneId>,
}

/// A drag that started on a splitter: its key, so each splitter answers only its own.
#[derive(Clone)]
struct SeamDrag(SharedString);

/// Dragging a splitter shows nothing under the pointer; the panes move instead.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A [`DockTree`] on screen.
///
/// # Use when
/// Windows the user arranges: tab them together, split the room, float them out (Lidar's Entities, Camera, Output).
/// # Don't use when
/// A fixed pair of panes: use `SizedPane` and `Splitter`, or `VerticalSplit`.
/// # Example
/// ```ignore
/// DockView::new("dock", &tree, |pane| Tab::new(pane.clone()), |pane, _, _| text(Text::Body, pane.clone()).into_any_element())
///     .on_event(|event, _, cx| app.update(cx, |a, cx| a.tree.apply(&event)))
/// ```
#[derive(IntoElement)]
pub struct DockView {
    id: SharedString,
    tree: Rc<DockTree>,
    tab: TabOf,
    body: BodyOf,
    on_event: Option<Emit>,
    only: Option<AreaId>,
    locked: bool,
}

impl DockView {
    /// `tab` makes the tab for a pane; `body` draws a pane's content. Both are called for the shown panes only
    /// (`body`) or every pane (`tab`) each time the dock draws.
    pub fn new(
        id: impl Into<SharedString>,
        tree: &DockTree,
        tab: impl Fn(&PaneId) -> Tab + 'static,
        body: impl Fn(&PaneId, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        DockView { id: id.into(), tree: Rc::new(tree.clone()), tab: Rc::new(tab), body: Rc::new(body), on_event: None, only: None, locked: false }
    }
    /// Called for each thing the user does; the app applies it to its tree.
    pub fn on_event(mut self, handler: impl Fn(DockEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_event = Some(Rc::new(handler));
        self
    }
    /// Draws one floating area alone (a floating tool window's content). Its tabs reorder and its splitters are
    /// absent; there is no dock edge to dock to and nowhere to float to.
    pub fn floating(mut self, area: AreaId) -> Self {
        self.only = Some(area);
        self
    }
    /// Tabs neither drag nor accept drops (Lock Window Positions); choosing tabs and resizing splits still work.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}

/// Everything a node's drawing needs.
struct Cx {
    id: SharedString,
    tree: Rc<DockTree>,
    tab: TabOf,
    body: BodyOf,
    emit: Emit,
    ui: Entity<DockUi>,
    locked: bool,
}

impl RenderOnce for DockView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ui: Entity<DockUi> = window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-ui", self.id))), cx, |_, _| DockUi::default());
        let emit: Emit = self.on_event.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let p = Theme::get(cx).palette;
        let edges = self.only.is_none();
        let root: Option<DockNode> = match self.only {
            Some(area) => self.tree.floating().iter().find(|f| f.area.id == area).map(|f| DockNode::Area(f.area.clone())),
            None => self.tree.root().cloned(),
        };
        let dock = Cx { id: self.id.clone(), tree: self.tree, tab: self.tab, body: self.body, emit: emit.clone(), ui: ui.clone(), locked: self.locked };
        let content = match &root {
            Some(node) => node_view(&dock, node, &[], window, cx),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(crate::primitives::text(Text::Body, "No windows").fg(Fg::Muted))
                .into_any_element(),
        };
        let overlay = drop_overlay(&ui, cx);
        let prefix = format!("{}-area-", self.id);
        let (measure, over, dropped, released, released_out) = (ui.clone(), ui.clone(), (ui.clone(), dock.tree.clone(), emit.clone(), prefix.clone()), ui.clone(), (ui.clone(), emit));
        let (edges_over, edges_drop) = (edges, edges);
        let moving_tree = dock.tree.clone();
        div()
            .id(ElementId::from(self.id.clone()))
            .role(Role::Group)
            .aria_label("Windows")
            .test_support()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(p.base.hsla())
            .on_prepaint(move |bounds, _, cx| measure.update(cx, |u, _| u.root = rect(bounds)))
            .on_drag_move(move |e: &DragMoveEvent<TabDrag>, _, cx| {
                let drag = e.drag(cx).clone();
                let Some(pane) = pane_of(&moving_tree, &prefix, &drag) else { return };
                over.update(cx, |u, _| {
                    let (x, y): (f32, f32) = (e.event.position.x.into(), e.event.position.y.into());
                    let areas: Vec<_> = u.areas.iter().map(|(id, r)| (*id, *r)).collect();
                    u.hover = target_at(u.root, &areas, x, y, edges_over);
                    u.dragging = Some(pane);
                });
            })
            .on_drop::<TabDrag>(move |drag, window, cx| {
                let (ui, tree, emit, prefix) = &dropped;
                let Some(pane) = pane_of(tree, prefix, drag) else { return };
                let at = window.mouse_position();
                let target = {
                    let u = ui.read(cx);
                    let areas: Vec<_> = u.areas.iter().map(|(id, r)| (*id, *r)).collect();
                    target_at(u.root, &areas, at.x.into(), at.y.into(), edges_drop)
                };
                ui.update(cx, |u, _| (u.hover, u.dragging) = (None, None));
                if let Some(target) = target {
                    emit(DockEvent::Move { pane, target }, window, cx);
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| released.update(cx, |u, _| (u.hover, u.dragging) = (None, None)))
            // A tab let go outside the dock floats where it was let go.
            .on_mouse_up_out(MouseButton::Left, move |e, window, cx| {
                let (ui, emit) = &released_out;
                let pane = ui.update(cx, |u, _| {
                    u.hover = None;
                    u.dragging.take()
                });
                if let Some(pane) = pane
                    && cx.has_active_drag()
                    && edges
                {
                    let origin = (e.position.x.into(), e.position.y.into());
                    emit(DockEvent::Move { pane, target: DropTarget::Float { origin } }, window, cx);
                }
            })
            .child(content)
            .children(overlay)
    }
}

fn rect(b: Bounds<Pixels>) -> Rect {
    (b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into())
}

/// The pane a drag carries, when it came from one of this dock's areas.
fn pane_of(tree: &DockTree, prefix: &str, drag: &TabDrag) -> Option<PaneId> {
    let area: AreaId = drag.strip.strip_prefix(prefix)?.parse().ok()?;
    tree.area(area)?.panes.get(drag.index).cloned()
}

fn node_view(dock: &Cx, node: &DockNode, path: &[usize], window: &mut Window, cx: &mut App) -> AnyElement {
    match node {
        DockNode::Area(_) => area_view(dock, node, window, cx),
        DockNode::Split(split) => split_view(dock, split, path, window, cx),
    }
}

fn split_view(dock: &Cx, split: &Split, path: &[usize], window: &mut Window, cx: &mut App) -> AnyElement {
    let row = split.axis == Axis::Row;
    let key = SharedString::from(format!("{}-split-{}", dock.id, path.iter().map(ToString::to_string).collect::<Vec<_>>().join("-")));
    let at = path.to_vec();
    let ui = dock.ui.clone();
    let mut out = div().id(ElementId::from(key.clone())).flex().size_full().min_w_0().min_h_0().on_prepaint(move |bounds, _, cx| {
        let extent: f32 = if row { bounds.size.width.into() } else { bounds.size.height.into() };
        ui.update(cx, |u, _| _ = u.extents.insert(at.clone(), extent));
    });
    if !row {
        out = out.flex_col();
    }
    let last = split.children.len() - 1;
    for (i, child) in split.children.iter().enumerate() {
        let mut inner = path.to_vec();
        inner.push(i);
        let mut cell = div().flex().min_w_0().min_h_0().overflow_hidden();
        cell.style().flex_grow = Some(split.shares[i]);
        cell.style().flex_shrink = Some(1.);
        cell.style().flex_basis = Some(px(0.).into());
        out = out.child(cell.child(node_view(dock, child, &inner, window, cx)));
        if i < last {
            out = out.child(seam(dock, split, path, i, &key, window, cx));
        }
    }
    out.into_any_element()
}

/// The splitter after child `i`: it moves share between children `i` and `i + 1`, following the pointer from where
/// it was pressed (GPUI starts a drag some px after the press, and the drag's own offset is from there).
fn seam(dock: &Cx, split: &Split, path: &[usize], i: usize, key: &SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let p = Theme::get(cx).palette;
    let row = split.axis == Axis::Row;
    let id = SharedString::from(format!("{key}-seam-{i}"));
    let (shares, at, emit) = (split.shares.clone(), path.to_vec(), dock.emit.clone());
    // Where the pointer and the shares were at the press; it outlives the frames the drag redraws.
    let pressed: Entity<(f32, Vec<f32>)> =
        window.use_keyed_state(ElementId::from(SharedString::from(format!("{id}-pressed"))), cx, |_, _| (0., Vec::new()));
    let (down, moved, drag_key) = (pressed.clone(), pressed, SharedString::from(id.to_string()));
    let (accent, line) = (p.accent.hsla(), p.border.hsla());
    let extent_of = {
        let (ui, at) = (dock.ui.clone(), path.to_vec());
        move |cx: &App| ui.read(cx).extents.get(&at).copied().unwrap_or(0.)
    };
    let n = split.children.len();
    let mut bar = div()
        .id(ElementId::from(id.clone()))
        .group(id.clone())
        .role(Role::Splitter)
        .aria_label(if row { "Resize the windows beside it" } else { "Resize the windows above and below it" })
        .aria_value(format!("{:.0}%", shares[i] * 100.))
        .test_support()
        .flex_none()
        .relative()
        .occlude()
        .on_mouse_down(MouseButton::Left, move |e, _, cx| {
            let at = if row { e.position.x } else { e.position.y };
            down.update(cx, |d, _| *d = (at.into(), shares.clone()));
        })
        .on_drag(SeamDrag(drag_key.clone()), |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(move |e: &DragMoveEvent<SeamDrag>, window, cx| {
            if e.drag(cx).0 != drag_key {
                return;
            }
            let (start, shares) = moved.read(cx).clone();
            let room = extent_of(cx) - HANDLE * (n as f32 - 1.);
            if room <= 0. || shares.len() != n {
                return;
            }
            let pointer: f32 = if row { e.event.position.x } else { e.event.position.y }.into();
            let next = moved_shares(&shares, i, (pointer - start) / room, MIN_PANE / room);
            emit(DockEvent::Resize { path: at.clone(), shares: next }, window, cx);
        });
    bar = if row { bar.h_full().w(px(HANDLE)).cursor_col_resize() } else { bar.w_full().h(px(HANDLE)).cursor_row_resize() };
    let hairline = div().id("seam-line").absolute().bg(line).group_hover(id.clone(), move |s| s.bg(accent)).group_active(id, move |s| s.bg(accent));
    let hairline = if row {
        hairline.top_0().bottom_0().left(px(HANDLE / 2. - 0.5)).w(px(1.))
    } else {
        hairline.left_0().right_0().top(px(HANDLE / 2. - 0.5)).h(px(1.))
    };
    bar.child(hairline).into_any_element()
}

/// `shares` with `delta` (a fraction of the room) moved from child `i + 1` to child `i`, neither going below `min`.
pub fn moved_shares(shares: &[f32], i: usize, delta: f32, min: f32) -> Vec<f32> {
    let mut next = shares.to_vec();
    let pair = shares[i] + shares[i + 1];
    let min = min.min(pair / 2.);
    let first = (shares[i] + delta).clamp(min, pair - min);
    next[i] = first;
    next[i + 1] = pair - first;
    next
}

fn area_view(dock: &Cx, node: &DockNode, window: &mut Window, cx: &mut App) -> AnyElement {
    let DockNode::Area(area) = node else { return div().into_any_element() };
    let p = Theme::get(cx).palette;
    let strip_id = SharedString::from(format!("{}-area-{}", dock.id, area.id));
    let tabs: Vec<Tab> = area.panes.iter().map(|pane| (dock.tab)(pane)).collect();
    let panes = area.panes.clone();
    let (select, close) = (dock.emit.clone(), dock.emit.clone());
    let mut strip = TabStrip::new(strip_id.clone(), "Windows", tabs, area.active).on_event(move |event, window, cx| {
        let event = match event {
            TabEvent::Select(i) => panes.get(i).map(|p| DockEvent::Select(p.clone())),
            TabEvent::Close(i) => panes.get(i).map(|p| DockEvent::Close(p.clone())),
            TabEvent::Menu(_) => None,
        };
        if let Some(event) = event {
            select(event, window, cx);
        }
    });
    if !dock.locked {
        let (tree, prefix, ui, area_id) = (dock.tree.clone(), format!("{}-area-", dock.id), dock.ui.clone(), area.id);
        strip = strip.on_drop(move |drag, before, window, cx| {
            let Some(pane) = pane_of(&tree, &prefix, &drag) else { return };
            ui.update(cx, |u, _| (u.hover, u.dragging) = (None, None));
            let count = tree.area(area_id).map_or(0, |a| a.panes.len());
            let before = (before < count).then_some(before);
            close(DockEvent::Move { pane, target: DropTarget::Tabs { area: area_id, before } }, window, cx);
        });
    }
    let body = area.current().map(|pane| (dock.body)(pane, window, cx));
    let ui = dock.ui.clone();
    let id = area.id;
    div()
        .id(ElementId::from(SharedString::from(format!("{}-panel-{}", dock.id, area.id))))
        .role(Role::Group)
        .aria_label(area.current().cloned().unwrap_or_default())
        .test_support()
        .flex()
        .flex_col()
        .size_full()
        .min_w_0()
        .min_h_0()
        .bg(p.card.hsla())
        .on_prepaint(move |bounds, _, cx| ui.update(cx, |u, _| _ = u.areas.insert(id, rect(bounds))))
        .child(strip)
        .child(div().flex_1().min_h_0().min_w_0().overflow_hidden().children(body))
        .into_any_element()
}

/// The rectangle a drop would fill, in the dock's own coordinates, while a tab is dragged over it.
fn drop_overlay(ui: &Entity<DockUi>, cx: &App) -> Option<AnyElement> {
    if !cx.has_active_drag() {
        return None;
    }
    let u = ui.read(cx);
    let (l, t, w, h) = shown_rect(u, u.hover.as_ref()?)?;
    let (rl, rt, _, _) = u.root;
    let p = Theme::get(cx).palette;
    Some(
        div()
            .absolute()
            .left(px(l - rl))
            .top(px(t - rt))
            .w(px(w))
            .h(px(h))
            .rounded(Radius::Md.px())
            .border_2()
            .border_color(p.accent.hsla())
            .bg(p.accent.with_alpha(0.18).hsla())
            .into_any_element(),
    )
}

/// What a target looks like on screen: the area for its tabs, the half beside it, the fifth along an edge.
pub fn shown_rect_for(root: Rect, areas: &HashMap<AreaId, Rect>, target: &DropTarget) -> Option<Rect> {
    let half = |(l, t, w, h): Rect, side: Side| match side {
        Side::Left => (l, t, w / 2., h),
        Side::Right => (l + w / 2., t, w / 2., h),
        Side::Top => (l, t, w, h / 2.),
        Side::Bottom => (l, t + h / 2., w, h / 2.),
    };
    match target {
        DropTarget::Tabs { area, .. } => areas.get(area).copied(),
        DropTarget::Beside { area, side } => areas.get(area).map(|r| half(*r, *side)),
        DropTarget::Edge(side) => {
            let (l, t, w, h) = root;
            Some(match side {
                Side::Left => (l, t, w * 0.2, h),
                Side::Right => (l + w * 0.8, t, w * 0.2, h),
                Side::Top => (l, t, w, h * 0.2),
                Side::Bottom => (l, t + h * 0.8, w, h * 0.2),
            })
        }
        DropTarget::Float { .. } => None,
    }
}

fn shown_rect(u: &DockUi, target: &DropTarget) -> Option<Rect> {
    shown_rect_for(u.root, &u.areas, target)
}

// --- Stories ------------------------------------------------------------------------------------------------

/// The dock's stories: a Radiant-like layout the gallery (and `chase drag`) can rearrange.
pub fn stories() -> Stories {
    vec![Story { name: "shell/dock", render: dock_story }, Story { name: "shell/dock-floated", render: dock_floated_story }]
}

struct DockDemo {
    tree: DockTree,
    last: String,
}

fn demo_area(id: AreaId, panes: &[&str]) -> DockNode {
    DockNode::Area(crate::dock::Area { id, panes: panes.iter().map(|p| PaneId::from((*p).to_owned())).collect(), active: 0 })
}

fn demo_tree() -> DockTree {
    let right = DockNode::Split(Split { axis: Axis::Column, children: vec![demo_area(2, &["Entities", "Textures"]), demo_area(3, &["Console"])], shares: vec![0.65, 0.35] });
    let root = DockNode::Split(Split { axis: Axis::Row, children: vec![demo_area(0, &["Camera"]), demo_area(1, &["XY", "Front"]), right], shares: vec![0.4, 0.3, 0.3] });
    DockTree::from_parts(Some(root), Vec::new())
}

fn dock_story_with(window: &mut Window, cx: &mut App, key: &'static str, floated: bool) -> AnyElement {
    let state = window.use_keyed_state(key, cx, move |_, _| {
        let mut tree = demo_tree();
        if floated {
            tree.move_pane("Textures", &DropTarget::Float { origin: (640., 80.) });
        }
        DockDemo { tree, last: "Nothing yet".into() }
    });
    let demo = state.read(cx);
    let (tree, last) = (demo.tree.clone(), demo.last.clone());
    let sink = state.clone();
    let dock = DockView::new(
        key,
        &tree,
        |pane| Tab::new(pane.clone()),
        |pane, _, _| {
            crate::primitives::vstack().grow().pad(Space::S4).child(text(Text::Body, pane.clone())).into_any_element()
        },
    )
    .on_event(move |event, _, cx| {
        sink.update(cx, |d, cx| {
            d.last = format!("{event:?}");
            d.tree.apply(&event);
            cx.notify();
        });
    });
    let floats = tree.floating().iter().map(|f| format!("{} at {:.0}, {:.0}", f.area.panes.join(", "), f.origin.0, f.origin.1)).collect::<Vec<_>>();
    vstack()
        .grow()
        .gap(Space::S3)
        .child(hstack().grow().child(dock))
        .child(text(Text::Caption, format!("Last event: {last}")).fg(Fg::Muted))
        .child(text(Text::Caption, if floats.is_empty() { "Nothing floating".to_owned() } else { format!("Floating: {}", floats.join("; ")) }).fg(Fg::Muted))
        .into_any_element()
}

fn dock_story(window: &mut Window, cx: &mut App) -> AnyElement {
    dock_story_with(window, cx, "story-dock", false)
}

fn dock_floated_story(window: &mut Window, cx: &mut App) -> AnyElement {
    dock_story_with(window, cx, "story-dock-floated", true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_splitter_moves_share_between_its_two_neighbours_only() {
        let next = moved_shares(&[0.25, 0.25, 0.5], 0, 0.1, 0.05);
        assert!((next[0] - 0.35).abs() < 1e-6 && (next[1] - 0.15).abs() < 1e-6 && (next[2] - 0.5).abs() < 1e-6, "{next:?}");
    }

    #[test]
    fn a_splitter_stops_where_a_neighbour_reaches_its_minimum() {
        let next = moved_shares(&[0.25, 0.25, 0.5], 0, 5., 0.05);
        assert!((next[1] - 0.05).abs() < 1e-6, "{next:?}");
        let back = moved_shares(&[0.25, 0.25, 0.5], 0, -5., 0.05);
        assert!((back[0] - 0.05).abs() < 1e-6, "{back:?}");
    }

    #[test]
    fn a_minimum_larger_than_the_pair_splits_it_evenly() {
        let next = moved_shares(&[0.02, 0.02, 0.96], 0, 1., 0.5);
        assert!((next[0] - 0.02).abs() < 1e-6 && (next[1] - 0.02).abs() < 1e-6, "{next:?}");
    }

    #[test]
    fn targets_show_where_the_tab_would_land() {
        let root = (0., 0., 1000., 500.);
        let areas = HashMap::from([(7, (100., 0., 400., 500.))]);
        assert_eq!(shown_rect_for(root, &areas, &DropTarget::Tabs { area: 7, before: None }), Some((100., 0., 400., 500.)));
        assert_eq!(shown_rect_for(root, &areas, &DropTarget::Beside { area: 7, side: Side::Right }), Some((300., 0., 200., 500.)));
        assert_eq!(shown_rect_for(root, &areas, &DropTarget::Edge(Side::Bottom)), Some((0., 400., 1000., 100.)));
        assert_eq!(shown_rect_for(root, &areas, &DropTarget::Float { origin: (1., 1.) }), None);
    }
}
