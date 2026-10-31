//! The dock tree: the rules behind a window of tabbed areas the user rearranges by dragging. No drawing here (that is
//! `dock_view`); everything is plain data, so the app can save a layout, restore it and test its own moves.
//!
//! A tree is splits of N children with shares, and areas (tab groups) at the leaves. Areas can also float: a floating
//! area is a tab group with an origin and size, which the app shows in a tool window of its own.
//!
//! Every move ends by pruning: an emptied area goes, a split left with one child is replaced by it, a split inside a
//! split of the same direction is merged into it, and shares are made to sum to 1 again.

use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};

/// A pane's name: the app's own key for a window it can show (`"Entities"`, `"Output"`).
pub type PaneId = SharedString;
/// A tab group's number. Stable while the group lives; a layout restored from a file keeps them.
pub type AreaId = u32;

/// The size a floating area gets when a tab is dropped out of the dock.
pub const FLOAT_SIZE: (f32, f32) = (360., 280.);

/// Which way a split lays its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    /// Side by side, left to right.
    Row,
    /// Stacked, top to bottom.
    Column,
}

/// A side of an area, or of the whole dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    /// The direction a split on this side runs.
    pub fn axis(self) -> Axis {
        match self {
            Side::Left | Side::Right => Axis::Row,
            Side::Top | Side::Bottom => Axis::Column,
        }
    }
    /// Whether the new neighbour comes before (left of, above) what it is beside.
    pub fn leading(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
}

/// A tab group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub id: AreaId,
    pub panes: Vec<PaneId>,
    /// The index of the shown pane.
    pub active: usize,
}

impl Area {
    /// The shown pane.
    pub fn current(&self) -> Option<&PaneId> {
        self.panes.get(self.active)
    }
}

/// Children laid out along `axis`, each taking its share of the room (the shares sum to 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Split {
    pub axis: Axis,
    pub children: Vec<DockNode>,
    pub shares: Vec<f32>,
}

/// A node of the tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DockNode {
    Split(Split),
    Area(Area),
}

/// A tab group in a window of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Floating {
    pub area: Area,
    /// Top-left, in logical px: of the screen when the app opens it as a tool window.
    pub origin: (f32, f32),
    pub size: (f32, f32),
}

/// Where a dragged tab goes.
#[derive(Clone, Debug, PartialEq)]
pub enum DropTarget {
    /// Into an area's tabs, before tab `before` (`None`: after the last).
    Tabs { area: AreaId, before: Option<usize> },
    /// Into a new area beside an area, taking half of its room.
    Beside { area: AreaId, side: Side },
    /// Into a new area along an edge of the whole dock, taking a fifth of it.
    Edge(Side),
    /// Out of the dock into a floating area at `origin`.
    Float { origin: (f32, f32) },
}

/// What a dock's view reports; [`DockTree::apply`] does it.
#[derive(Clone, Debug, PartialEq)]
pub enum DockEvent {
    /// A tab was chosen.
    Select(PaneId),
    /// A tab's close mark.
    Close(PaneId),
    /// A tab was dropped.
    Move { pane: PaneId, target: DropTarget },
    /// A splitter was dragged: the split at `path` (child indices from the root) has new shares.
    Resize { path: Vec<usize>, shares: Vec<f32> },
}

/// The whole layout.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DockTree {
    root: Option<DockNode>,
    floating: Vec<Floating>,
    next_id: AreaId,
}

/// The share of an area that a new neighbour takes.
const EDGE_SHARE: f32 = 0.2;

impl DockTree {
    pub fn new() -> Self {
        Self::default()
    }

    /// A tree from a root (a restored layout); ids are kept and the rest of the tree is made consistent.
    pub fn from_parts(root: Option<DockNode>, floating: Vec<Floating>) -> Self {
        let mut tree = DockTree { root, floating, next_id: 0 };
        tree.next_id = tree.max_id().map_or(0, |m| m + 1);
        tree.prune();
        tree
    }

    pub fn root(&self) -> Option<&DockNode> {
        self.root.as_ref()
    }

    pub fn floating(&self) -> &[Floating] {
        &self.floating
    }

    /// An area, docked or floating.
    pub fn area(&self, id: AreaId) -> Option<&Area> {
        self.areas().into_iter().find(|a| a.id == id)
    }

    /// Every area, docked first (left to right, top to bottom), then floating.
    pub fn areas(&self) -> Vec<&Area> {
        fn walk<'a>(node: &'a DockNode, out: &mut Vec<&'a Area>) {
            match node {
                DockNode::Area(a) => out.push(a),
                DockNode::Split(s) => s.children.iter().for_each(|c| walk(c, out)),
            }
        }
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            walk(root, &mut out);
        }
        out.extend(self.floating.iter().map(|f| &f.area));
        out
    }

    /// Every pane in the tree.
    pub fn panes(&self) -> Vec<PaneId> {
        self.areas().into_iter().flat_map(|a| a.panes.iter().cloned()).collect()
    }

    /// The area holding `pane`.
    pub fn area_of(&self, pane: &str) -> Option<AreaId> {
        self.areas().into_iter().find(|a| a.panes.iter().any(|p| p == pane)).map(|a| a.id)
    }

    /// Whether `area` is a floating one.
    pub fn is_floating(&self, area: AreaId) -> bool {
        self.floating.iter().any(|f| f.area.id == area)
    }

    /// Puts a pane that is not in the tree anywhere yet. False when it already is, or the target is not there.
    pub fn add_pane(&mut self, pane: impl Into<PaneId>, target: &DropTarget) -> bool {
        let pane = pane.into();
        if self.area_of(&pane).is_some() {
            return false;
        }
        let placed = self.insert(pane, target);
        self.prune();
        placed
    }

    /// Moves a pane in the tree. False (and nothing changes) when the pane or the target is not there, or the move
    /// would leave things as they are.
    pub fn move_pane(&mut self, pane: &str, target: &DropTarget) -> bool {
        let Some(from) = self.area_of(pane) else { return false };
        if !self.target_exists(target) {
            return false;
        }
        let alone = self.area(from).is_some_and(|a| a.panes.len() == 1);
        let same_spot = match target {
            DropTarget::Beside { area, .. } => *area == from && alone,
            DropTarget::Tabs { area, before } => {
                let last = self.area(from).is_some_and(|a| a.panes.last().is_some_and(|p| p == pane));
                *area == from && (alone || (before.is_none() && last))
            }
            _ => false,
        };
        if same_spot {
            return false;
        }
        let before = self.snapshot();
        let (pane, index) = self.detach(pane);
        // Within one area the index counts the tab that just left.
        let target = match target {
            DropTarget::Tabs { area, before: Some(b) } if *area == from && *b > index => DropTarget::Tabs { area: *area, before: Some(b - 1) },
            other => other.clone(),
        };
        if self.insert(pane, &target) {
            self.prune();
            true
        } else {
            self.restore(before);
            false
        }
    }

    /// Takes a pane out of the tree.
    pub fn close_pane(&mut self, pane: &str) -> bool {
        if self.area_of(pane).is_none() {
            return false;
        }
        self.detach(pane);
        self.prune();
        true
    }

    /// Shows `pane` in its area.
    pub fn select(&mut self, pane: &str) -> bool {
        for area in self.areas_mut() {
            if let Some(i) = area.panes.iter().position(|p| p == pane) {
                area.active = i;
                return true;
            }
        }
        false
    }

    /// The shares of the split at `path`.
    pub fn shares(&self, path: &[usize]) -> Option<&[f32]> {
        match self.node_at(path)? {
            DockNode::Split(s) => Some(&s.shares),
            DockNode::Area(_) => None,
        }
    }

    /// Sets the shares of the split at `path` (scaled to sum to 1). False when there is no such split or the count
    /// differs.
    pub fn set_shares(&mut self, path: &[usize], shares: &[f32]) -> bool {
        let Some(DockNode::Split(s)) = self.node_at_mut(path) else { return false };
        if s.shares.len() != shares.len() || shares.iter().any(|v| !v.is_finite() || *v <= 0.) {
            return false;
        }
        s.shares = normalised(shares);
        true
    }

    /// Moves and resizes a floating area (the app tells the tree where the user left the window).
    pub fn set_float_rect(&mut self, area: AreaId, origin: (f32, f32), size: (f32, f32)) -> bool {
        match self.floating.iter_mut().find(|f| f.area.id == area) {
            Some(f) => {
                f.origin = origin;
                f.size = size;
                true
            }
            None => false,
        }
    }

    /// Does what the view reported. True when the tree changed.
    pub fn apply(&mut self, event: &DockEvent) -> bool {
        match event {
            DockEvent::Select(pane) => self.select(pane),
            DockEvent::Close(pane) => self.close_pane(pane),
            DockEvent::Move { pane, target } => self.move_pane(pane, target),
            DockEvent::Resize { path, shares } => self.set_shares(path, shares),
        }
    }

    // --- internals ---------------------------------------------------------------------------------------

    fn snapshot(&self) -> (Option<DockNode>, Vec<Floating>, AreaId) {
        (self.root.clone(), self.floating.clone(), self.next_id)
    }

    fn restore(&mut self, (root, floating, next_id): (Option<DockNode>, Vec<Floating>, AreaId)) {
        self.root = root;
        self.floating = floating;
        self.next_id = next_id;
    }

    fn max_id(&self) -> Option<AreaId> {
        self.areas().into_iter().map(|a| a.id).max()
    }

    fn areas_mut(&mut self) -> Vec<&mut Area> {
        fn walk<'a>(node: &'a mut DockNode, out: &mut Vec<&'a mut Area>) {
            match node {
                DockNode::Area(a) => out.push(a),
                DockNode::Split(s) => s.children.iter_mut().for_each(|c| walk(c, out)),
            }
        }
        let mut out = Vec::new();
        if let Some(root) = &mut self.root {
            walk(root, &mut out);
        }
        out.extend(self.floating.iter_mut().map(|f| &mut f.area));
        out
    }

    fn node_at(&self, path: &[usize]) -> Option<&DockNode> {
        let mut node = self.root.as_ref()?;
        for &i in path {
            node = match node {
                DockNode::Split(s) => s.children.get(i)?,
                DockNode::Area(_) => return None,
            };
        }
        Some(node)
    }

    fn node_at_mut(&mut self, path: &[usize]) -> Option<&mut DockNode> {
        let mut node = self.root.as_mut()?;
        for &i in path {
            node = match node {
                DockNode::Split(s) => s.children.get_mut(i)?,
                DockNode::Area(_) => return None,
            };
        }
        Some(node)
    }

    fn target_exists(&self, target: &DropTarget) -> bool {
        match target {
            DropTarget::Tabs { area, .. } => self.area(*area).is_some(),
            DropTarget::Beside { area, .. } => self.area(*area).is_some() && !self.is_floating(*area),
            DropTarget::Edge(_) | DropTarget::Float { .. } => true,
        }
    }

    /// Removes `pane` from its area, keeping the area (even if empty; `prune` removes it). Returns the pane and the
    /// index it had.
    fn detach(&mut self, pane: &str) -> (PaneId, usize) {
        for area in self.areas_mut() {
            if let Some(i) = area.panes.iter().position(|p| p == pane) {
                let removed = area.panes.remove(i);
                // The right neighbour takes over, else the left (Apex's close rule).
                if i < area.active {
                    area.active -= 1;
                }
                area.active = area.active.min(area.panes.len().saturating_sub(1));
                return (removed, i);
            }
        }
        (SharedString::from(pane.to_owned()), 0)
    }

    fn fresh_area(&mut self, pane: PaneId) -> Area {
        let id = self.next_id;
        self.next_id += 1;
        Area { id, panes: vec![pane], active: 0 }
    }

    fn insert(&mut self, pane: PaneId, target: &DropTarget) -> bool {
        match target {
            DropTarget::Tabs { area, before } => {
                let Some(a) = self.areas_mut().into_iter().find(|a| a.id == *area) else { return false };
                let at = before.map_or(a.panes.len(), |b| b.min(a.panes.len()));
                a.panes.insert(at, pane);
                a.active = at;
                true
            }
            DropTarget::Beside { area, side } => {
                if self.is_floating(*area) || self.area(*area).is_none() {
                    return false;
                }
                let mut new = Some(DockNode::Area(self.fresh_area(pane)));
                self.root.as_mut().is_some_and(|root| beside(root, *area, &mut new, *side))
            }
            DropTarget::Edge(side) => {
                let new = DockNode::Area(self.fresh_area(pane));
                self.root = Some(match self.root.take() {
                    None => new,
                    Some(root) => along_edge(root, new, *side),
                });
                true
            }
            DropTarget::Float { origin } => {
                let area = self.fresh_area(pane);
                self.floating.push(Floating { area, origin: *origin, size: FLOAT_SIZE });
                true
            }
        }
    }

    fn prune(&mut self) {
        self.root = self.root.take().and_then(prune_node);
        self.floating.retain(|f| !f.area.panes.is_empty());
    }
}

fn normalised(shares: &[f32]) -> Vec<f32> {
    let total: f32 = shares.iter().sum();
    if total <= 0. {
        let n = shares.len().max(1) as f32;
        return shares.iter().map(|_| 1. / n).collect();
    }
    shares.iter().map(|s| s / total).collect()
}

/// Puts `new` beside the area `target` somewhere in `node`. True when the area was found (and `new` taken).
fn beside(node: &mut DockNode, target: AreaId, new: &mut Option<DockNode>, side: Side) -> bool {
    if matches!(node, DockNode::Area(a) if a.id == target) {
        let Some(added) = new.take() else { return false };
        let old = std::mem::replace(node, DockNode::Area(Area { id: target, panes: Vec::new(), active: 0 }));
        let children = if side.leading() { vec![added, old] } else { vec![old, added] };
        *node = DockNode::Split(Split { axis: side.axis(), children, shares: vec![0.5, 0.5] });
        return true;
    }
    let DockNode::Split(s) = node else { return false };
    let direct = s.children.iter().position(|c| matches!(c, DockNode::Area(a) if a.id == target));
    if let (Some(i), true) = (direct, s.axis == side.axis()) {
        let Some(added) = new.take() else { return false };
        let half = s.shares[i] / 2.;
        s.shares[i] = half;
        let at = if side.leading() { i } else { i + 1 };
        s.shares.insert(at, half);
        s.children.insert(at, added);
        return true;
    }
    s.children.iter_mut().any(|c| beside(c, target, new, side))
}

fn along_edge(root: DockNode, new: DockNode, side: Side) -> DockNode {
    match root {
        DockNode::Split(mut s) if s.axis == side.axis() => {
            for share in &mut s.shares {
                *share *= 1. - EDGE_SHARE;
            }
            if side.leading() {
                s.children.insert(0, new);
                s.shares.insert(0, EDGE_SHARE);
            } else {
                s.children.push(new);
                s.shares.push(EDGE_SHARE);
            }
            DockNode::Split(s)
        }
        other => {
            let (children, shares) =
                if side.leading() { (vec![new, other], vec![EDGE_SHARE, 1. - EDGE_SHARE]) } else { (vec![other, new], vec![1. - EDGE_SHARE, EDGE_SHARE]) };
            DockNode::Split(Split { axis: side.axis(), children, shares })
        }
    }
}

/// Removes what is empty, merges what is redundant. `None` when nothing is left.
fn prune_node(node: DockNode) -> Option<DockNode> {
    match node {
        DockNode::Area(a) => (!a.panes.is_empty()).then_some(DockNode::Area(a)),
        DockNode::Split(s) => {
            let mut children = Vec::new();
            let mut shares = Vec::new();
            for (child, share) in s.children.into_iter().zip(s.shares) {
                match prune_node(child) {
                    // A split of the same direction inside this one is merged into it.
                    Some(DockNode::Split(inner)) if inner.axis == s.axis => {
                        for (c, sh) in inner.children.into_iter().zip(normalised(&inner.shares)) {
                            children.push(c);
                            shares.push(share * sh);
                        }
                    }
                    Some(other) => {
                        children.push(other);
                        shares.push(share);
                    }
                    None => {}
                }
            }
            match children.len() {
                0 => None,
                1 => children.pop(),
                _ => Some(DockNode::Split(Split { axis: s.axis, children, shares: normalised(&shares) })),
            }
        }
    }
}

// --- Drop zones ---------------------------------------------------------------------------------------------

/// A rectangle in the dock's own coordinates: left, top, width, height.
pub type Rect = (f32, f32, f32, f32);

/// How wide the strip along the dock's outer edge is that means "dock to the window's edge", in px.
pub const EDGE_BAND: f32 = 14.;

/// Where in an area (of `width` × `height`) a point at (`x`, `y`) from its top-left drops: the outer quarter on a
/// side is "beside" that side (a corner goes to the nearer side), the middle is "into its tabs".
pub fn zone_at(width: f32, height: f32, x: f32, y: f32) -> Option<ZoneHit> {
    if width <= 0. || height <= 0. || !(0. ..=width).contains(&x) || !(0. ..=height).contains(&y) {
        return None;
    }
    let (fx, fy) = (x / width, y / height);
    let edge = |v: f32| v.min(1. - v);
    if edge(fx) >= 0.25 && edge(fy) >= 0.25 {
        return Some(ZoneHit::Center);
    }
    // Normalised distance to each side; the nearest wins.
    let sides = [(fx, Side::Left), (1. - fx, Side::Right), (fy, Side::Top), (1. - fy, Side::Bottom)];
    sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, side)| ZoneHit::Side(side))
}

/// A hit in an area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneHit {
    Center,
    Side(Side),
}

/// Which edge of the dock (`root`, any origin) a point is within [`EDGE_BAND`] of: a corner goes to the nearer.
pub fn edge_at(root: Rect, x: f32, y: f32) -> Option<Side> {
    let (l, t, w, h) = root;
    if x < l || y < t || x > l + w || y > t + h {
        return None;
    }
    let near = [(x - l, Side::Left), (l + w - x, Side::Right), (y - t, Side::Top), (t + h - y, Side::Bottom)];
    near.into_iter().filter(|(d, _)| *d < EDGE_BAND).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, side)| side)
}

/// What dropping at (`x`, `y`) does. `areas` are the docked areas' rectangles in the same coordinates as `root`;
/// a point outside `root` floats at its own position. A point in `root` but over no area (a splitter) drops nothing.
/// `edges` is false in a floating area's own window, where there is no dock edge to dock to.
pub fn target_at(root: Rect, areas: &[(AreaId, Rect)], x: f32, y: f32, edges: bool) -> Option<DropTarget> {
    let (l, t, w, h) = root;
    if x < l || y < t || x > l + w || y > t + h {
        return edges.then_some(DropTarget::Float { origin: (x, y) });
    }
    if edges && let Some(side) = edge_at(root, x, y) {
        return Some(DropTarget::Edge(side));
    }
    let (area, (al, at, aw, ah)) = areas.iter().find(|(_, (al, at, aw, ah))| x >= *al && x <= al + aw && y >= *at && y <= at + ah)?;
    Some(match zone_at(*aw, *ah, x - al, y - at)? {
        ZoneHit::Center => DropTarget::Tabs { area: *area, before: None },
        ZoneHit::Side(side) => DropTarget::Beside { area: *area, side },
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)] // a failed setup should stop the test with its reason
mod tests {
    use super::*;

    fn pane(s: &str) -> PaneId {
        SharedString::from(s.to_owned())
    }

    fn area(id: AreaId, panes: &[&str]) -> DockNode {
        DockNode::Area(Area { id, panes: panes.iter().map(|p| pane(p)).collect(), active: 0 })
    }

    fn row(children: Vec<DockNode>, shares: Vec<f32>) -> DockNode {
        DockNode::Split(Split { axis: Axis::Row, children, shares })
    }

    /// Radiant-like: Camera | XY | Entities+Textures over Console.
    fn sample() -> DockTree {
        let right = DockNode::Split(Split { axis: Axis::Column, children: vec![area(2, &["Entities", "Textures"]), area(3, &["Console"])], shares: vec![0.7, 0.3] });
        DockTree::from_parts(Some(row(vec![area(0, &["Camera"]), area(1, &["XY"]), right], vec![0.4, 0.3, 0.3])), Vec::new())
    }

    fn sum(shares: &[f32]) -> f32 {
        shares.iter().sum()
    }

    #[test]
    fn restoring_keeps_ids_and_issues_new_ones_above() {
        let mut tree = sample();
        assert_eq!(tree.areas().len(), 4);
        assert!(tree.add_pane("Output", &DropTarget::Edge(Side::Bottom)));
        assert_eq!(tree.area_of("Output"), Some(4));
    }

    #[test]
    fn tab_moves_between_areas_and_becomes_the_shown_one() {
        let mut tree = sample();
        assert!(tree.move_pane("Textures", &DropTarget::Tabs { area: 3, before: Some(0) }));
        let console = tree.area(3).expect("area 3");
        assert_eq!(console.panes, vec![pane("Textures"), pane("Console")]);
        assert_eq!(console.current(), Some(&pane("Textures")));
        assert_eq!(tree.area(2).expect("area 2").panes, vec![pane("Entities")]);
    }

    #[test]
    fn reordering_within_an_area_counts_the_tab_that_left() {
        let mut tree = DockTree::from_parts(Some(area(0, &["a", "b", "c"])), Vec::new());
        // Drag a to before c: a lands between b and c.
        assert!(tree.move_pane("a", &DropTarget::Tabs { area: 0, before: Some(2) }));
        assert_eq!(tree.area(0).expect("area").panes, vec![pane("b"), pane("a"), pane("c")]);
        // Dropping the last tab after itself changes nothing.
        assert!(!tree.move_pane("c", &DropTarget::Tabs { area: 0, before: None }));
    }

    #[test]
    fn the_only_tab_of_an_area_cannot_split_its_own_area() {
        let mut tree = sample();
        let before = tree.clone();
        assert!(!tree.move_pane("Camera", &DropTarget::Beside { area: 0, side: Side::Right }));
        assert_eq!(tree, before);
    }

    #[test]
    fn emptying_an_area_removes_it_and_the_split_around_it() {
        let mut tree = sample();
        assert!(tree.move_pane("Console", &DropTarget::Tabs { area: 2, before: None }));
        // The column of Entities+Console collapsed to its one area, which merged into the row.
        let Some(DockNode::Split(root)) = tree.root() else { panic!("a split") };
        assert_eq!(root.axis, Axis::Row);
        assert_eq!(root.children.len(), 3);
        assert!((sum(&root.shares) - 1.).abs() < 1e-5);
        assert!(tree.area(3).is_none());
    }

    #[test]
    fn beside_in_a_split_of_the_same_direction_halves_that_childs_share() {
        let mut tree = sample();
        assert!(tree.move_pane("Console", &DropTarget::Beside { area: 1, side: Side::Right }));
        let Some(DockNode::Split(root)) = tree.root() else { panic!("a split") };
        assert_eq!(root.children.len(), 4);
        assert!((root.shares[1] - 0.15).abs() < 1e-5 && (root.shares[2] - 0.15).abs() < 1e-5, "{:?}", root.shares);
        assert!((sum(&root.shares) - 1.).abs() < 1e-5);
    }

    #[test]
    fn beside_across_the_direction_makes_a_split_of_two() {
        let mut tree = sample();
        assert!(tree.move_pane("Textures", &DropTarget::Beside { area: 0, side: Side::Bottom }));
        let Some(DockNode::Split(root)) = tree.root() else { panic!("a split") };
        let DockNode::Split(first) = &root.children[0] else { panic!("camera's column") };
        assert_eq!(first.axis, Axis::Column);
        assert_eq!(first.shares, vec![0.5, 0.5]);
        assert!(matches!(&first.children[1], DockNode::Area(a) if a.panes == vec![pane("Textures")]));
    }

    #[test]
    fn beside_a_nested_area_finds_it() {
        let mut tree = sample();
        assert!(tree.move_pane("XY", &DropTarget::Beside { area: 3, side: Side::Left }));
        assert_eq!(tree.panes().len(), 5);
        assert!(tree.area_of("XY").is_some());
        assert!(tree.area(1).is_none());
    }

    #[test]
    fn edge_drops_take_a_fifth_of_the_dock() {
        let mut tree = sample();
        assert!(tree.move_pane("Console", &DropTarget::Edge(Side::Left)));
        let Some(DockNode::Split(root)) = tree.root() else { panic!("a split") };
        assert!((root.shares[0] - 0.2).abs() < 1e-5);
        assert!((sum(&root.shares) - 1.).abs() < 1e-5);
        // Across the root's direction it wraps the root.
        assert!(tree.move_pane("Textures", &DropTarget::Edge(Side::Bottom)));
        let Some(DockNode::Split(root)) = tree.root() else { panic!("a split") };
        assert_eq!(root.axis, Axis::Column);
        assert_eq!(root.shares, vec![0.8, 0.2]);
    }

    #[test]
    fn floating_leaves_the_dock_and_keeps_its_origin() {
        let mut tree = sample();
        assert!(tree.move_pane("Textures", &DropTarget::Float { origin: (40., 60.) }));
        let floating = tree.floating();
        assert_eq!(floating.len(), 1);
        assert_eq!(floating[0].origin, (40., 60.));
        assert_eq!(floating[0].area.panes, vec![pane("Textures")]);
        assert!(tree.is_floating(floating[0].area.id));
        // Docking it back removes the floating area.
        assert!(tree.move_pane("Textures", &DropTarget::Tabs { area: 2, before: None }));
        assert!(tree.floating().is_empty());
    }

    #[test]
    fn a_floating_area_cannot_be_split_beside() {
        let mut tree = sample();
        assert!(tree.move_pane("Textures", &DropTarget::Float { origin: (0., 0.) }));
        let float = tree.floating()[0].area.id;
        let before = tree.clone();
        assert!(!tree.move_pane("Console", &DropTarget::Beside { area: float, side: Side::Left }));
        assert_eq!(tree, before, "a refused move leaves the tree as it was");
    }

    #[test]
    fn closing_the_last_pane_empties_the_dock() {
        let mut tree = DockTree::from_parts(Some(area(0, &["Only"])), Vec::new());
        assert!(tree.close_pane("Only"));
        assert!(tree.root().is_none());
        assert!(tree.add_pane("Back", &DropTarget::Edge(Side::Left)));
        assert_eq!(tree.panes(), vec![pane("Back")]);
    }

    #[test]
    fn closing_the_shown_tab_shows_its_right_neighbour_else_the_left() {
        let mut tree = DockTree::from_parts(Some(area(0, &["a", "b", "c"])), Vec::new());
        tree.select("b");
        tree.close_pane("b");
        assert_eq!(tree.area(0).and_then(Area::current), Some(&pane("c")));
        tree.close_pane("c");
        assert_eq!(tree.area(0).and_then(Area::current), Some(&pane("a")));
    }

    #[test]
    fn shares_are_set_scaled_and_read_back() {
        let mut tree = sample();
        assert!(tree.set_shares(&[], &[2., 1., 1.]));
        assert_eq!(tree.shares(&[]), Some([0.5, 0.25, 0.25].as_slice()));
        assert_eq!(tree.shares(&[2]), Some([0.7, 0.3].as_slice()));
        assert!(!tree.set_shares(&[], &[1., 1.]), "the count must match");
        assert!(!tree.set_shares(&[], &[1., 0., 1.]), "a pane cannot be squeezed to nothing");
        assert!(!tree.set_shares(&[0], &[1.]), "an area has no shares");
    }

    #[test]
    fn a_layout_survives_a_file() {
        let mut tree = sample();
        tree.move_pane("Textures", &DropTarget::Float { origin: (5., 6.) });
        let text = serde_json::to_string(&tree).expect("serialise");
        let back: DockTree = serde_json::from_str(&text).expect("parse");
        assert_eq!(back, tree);
    }

    #[test]
    fn unknown_panes_and_areas_are_refused() {
        let mut tree = sample();
        assert!(!tree.move_pane("Nope", &DropTarget::Edge(Side::Left)));
        assert!(!tree.move_pane("XY", &DropTarget::Tabs { area: 99, before: None }));
        assert!(!tree.add_pane("XY", &DropTarget::Edge(Side::Left)), "already docked");
    }

    #[test]
    fn zones_split_an_area_into_a_middle_and_four_sides() {
        assert_eq!(zone_at(400., 200., 200., 100.), Some(ZoneHit::Center));
        assert_eq!(zone_at(400., 200., 10., 100.), Some(ZoneHit::Side(Side::Left)));
        assert_eq!(zone_at(400., 200., 390., 100.), Some(ZoneHit::Side(Side::Right)));
        assert_eq!(zone_at(400., 200., 200., 10.), Some(ZoneHit::Side(Side::Top)));
        assert_eq!(zone_at(400., 200., 200., 190.), Some(ZoneHit::Side(Side::Bottom)));
        // A corner goes to the nearer side: 5 px from the left, 40 px from the top.
        assert_eq!(zone_at(400., 200., 5., 40.), Some(ZoneHit::Side(Side::Left)));
        assert_eq!(zone_at(400., 200., -1., 40.), None);
    }

    #[test]
    fn targets_follow_the_pointer_from_edge_to_area_to_outside() {
        let root = (0., 0., 600., 400.);
        let areas = [(0, (0., 0., 300., 400.)), (1, (300., 0., 300., 400.))];
        assert_eq!(target_at(root, &areas, 5., 200., true), Some(DropTarget::Edge(Side::Left)));
        assert_eq!(target_at(root, &areas, 450., 200., true), Some(DropTarget::Tabs { area: 1, before: None }));
        assert_eq!(target_at(root, &areas, 320., 200., true), Some(DropTarget::Beside { area: 1, side: Side::Left }));
        assert_eq!(target_at(root, &areas, 700., 200., true), Some(DropTarget::Float { origin: (700., 200.) }));
        assert_eq!(target_at(root, &areas, 700., 200., false), None, "a floating window's own dock has nowhere to float to");
        assert_eq!(target_at(root, &areas, 150., 200., false), Some(DropTarget::Tabs { area: 0, before: None }));
    }
}
