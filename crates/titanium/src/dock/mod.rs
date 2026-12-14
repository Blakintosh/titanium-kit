//! `titanium::dock`: windows the user arranges, on gpui-base's `DockArea`. Base owns the layout (a tree of splits and
//! tab groups per region, with stable ids), dragging tabs between groups and beside them, resizing, zoom and saving
//! the layout. Titanium adds:
//!
//! - **The look.** Tab groups get a [`TabStrip`](crate::tabs::TabStrip), dividers Titanium's resize handle, drops the
//!   accent placeholder (`skin`).
//! - **Floating windows.** A tab let go outside the dock, or "Float" on its menu, moves the pane into a tool window of
//!   its own holding a small `DockArea`. "Dock" (or closing the window's last tab and showing it again) puts it back.
//! - **Homes.** A pane closed and shown again ([`Dock::show`]) goes back where it was: its tab group if that still
//!   exists, else beside a pane it used to share a group with, else its region; a pane closed while floating floats
//!   again where it was.
//!
//! A pane is an entity implementing base's `Panel` (behaviour, saved state) and [`Pane`] (its tab), handed to the dock
//! as [`pane`]`(entity)`. Homes are kept by `panel_name`, so they suit tool panes, of which there is one each.

mod float;
mod skin;
mod stories;

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Point, Pixels, SharedString, Subscription, Task,
    WeakEntity, Window,
};
use serde::{Deserialize, Serialize};

pub use gpui_kit::base::dock::{
    DockArea, DockAreaState, DockLayout, DockPlacement, InsertTarget, NodeId, PaneNode, PaneRef, Panel, PanelBuildContext, PanelEvent,
    PanelId, PanelInfo, PanelRegistry, PanelState, PanelView, TabGroup, register_panel,
};
pub use gpui_kit::base::Placement;
pub(crate) use stories::stories;

use crate::tabs::Tab;
use float::Float;

/// The size a pane gets when it floats out of the dock.
pub const FLOAT_SIZE: (f32, f32) = (360., 280.);

/// A pane the dock can hold: base's [`Panel`] (behaviour and saved state) and the tab it shows.
pub trait Pane: Panel {
    /// The pane's tab: its title, and a glyph, changed mark or menu if it has them. The dock adds Float (or Dock)
    /// and Close to the menu, and drops the close mark when the pane isn't closable.
    fn tab(&self, cx: &App) -> Tab;
    /// The pane shows a native layer through a hole (`titanium::holes`, a 3D viewport): the dock paints no
    /// background behind it. Only in a dock made with [`DockOptions::holes`].
    fn holed(&self, _cx: &App) -> bool {
        false
    }
    /// Alone in its tab group, whether the pane shows a tab strip. One that draws its own header (a title, its own
    /// float and close) answers false; it moves through the dock's methods instead of a dragged tab.
    fn tab_bar(&self, _cx: &App) -> bool {
        true
    }
}

/// The presentation half behind a [`PaneHandle`]: what the skin asks of a pane that base's `PanelView` can't say.
trait PaneView: PanelView {
    fn tab(&self, cx: &App) -> Tab;
    fn holed(&self, cx: &App) -> bool;
    fn tab_bar(&self, cx: &App) -> bool;
    fn remove_from(&self, area: &Entity<DockArea>, window: &mut Window, cx: &mut App);
}

impl<P: Pane> PaneView for Entity<P> {
    fn tab(&self, cx: &App) -> Tab {
        self.read(cx).tab(cx)
    }
    fn holed(&self, cx: &App) -> bool {
        self.read(cx).holed(cx)
    }
    fn tab_bar(&self, cx: &App) -> bool {
        self.read(cx).tab_bar(cx)
    }
    fn remove_from(&self, area: &Entity<DockArea>, window: &mut Window, cx: &mut App) {
        let pane = self.clone();
        area.update(cx, |area, cx| area.remove_panel(pane, window, cx));
    }
}

/// A pane as the dock holds it: base's `PanelView` by delegation, and the tab the skin draws (recovered from base's
/// handle with [`PaneHandle::of`], since base's trait object can't be turned back into ours).
#[derive(Clone)]
pub struct PaneHandle(Arc<dyn PaneView>);

impl PaneHandle {
    pub fn new<P: Pane>(pane: Entity<P>) -> Self {
        PaneHandle(Arc::new(pane))
    }
    /// The handle behind one of base's, or `None` for a panel handed to base unwrapped (the skin then shows its
    /// `panel_name`).
    pub fn of(panel: &Arc<dyn PanelView>) -> Option<&PaneHandle> {
        panel.as_any().downcast_ref::<PaneHandle>()
    }
    pub fn tab(&self, cx: &App) -> Tab {
        self.0.tab(cx)
    }
    pub fn holed(&self, cx: &App) -> bool {
        self.0.holed(cx)
    }
    pub fn tab_bar(&self, cx: &App) -> bool {
        self.0.tab_bar(cx)
    }
}

/// `entity` as the dock holds it: pass this to `DockLayout::panel_view`, `DockArea::add_panel_view` or
/// [`Dock::show`].
pub fn pane<P: Pane>(entity: Entity<P>) -> Arc<dyn PanelView> {
    Arc::new(PaneHandle::new(entity))
}

impl PanelView for PaneHandle {
    fn panel_name(&self, cx: &App) -> &'static str {
        self.0.panel_name(cx)
    }
    fn panel_id(&self, cx: &App) -> PanelId {
        self.0.panel_id(cx)
    }
    fn closable(&self, cx: &App) -> bool {
        self.0.closable(cx)
    }
    fn zoomable(&self, cx: &App) -> bool {
        self.0.zoomable(cx)
    }
    fn visible(&self, cx: &App) -> bool {
        self.0.visible(cx)
    }
    fn set_active(&self, active: bool, window: &mut Window, cx: &mut App) {
        self.0.set_active(active, window, cx);
    }
    fn set_zoomed(&self, zoomed: bool, window: &mut Window, cx: &mut App) {
        self.0.set_zoomed(zoomed, window, cx);
    }
    fn on_added_to(&self, group: WeakEntity<TabGroup>, window: &mut Window, cx: &mut App) {
        self.0.on_added_to(group, window, cx);
    }
    fn on_removed(&self, window: &mut Window, cx: &mut App) {
        self.0.on_removed(window, cx);
    }
    fn view(&self) -> AnyView {
        self.0.view()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.focus_handle(cx)
    }
    fn dump(&self, cx: &App) -> PanelState {
        self.0.dump(cx)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Where a pane was docked: its region, its tab group while the app runs, its place in the group and the panes it
/// shared the group with (the way back when the group is gone, or after a restart).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DockedHome {
    pub placement: DockPlacement,
    #[serde(skip)]
    pub group: Option<NodeId>,
    pub index: usize,
    pub neighbours: Vec<String>,
    /// For a pane alone in its group: a pane in the group beside it, and which side of that group it sat on. Shown
    /// again with its group gone, it gets a group of its own there.
    #[serde(default)]
    pub beside: Option<(String, Placement)>,
}

/// Where a pane floated: its window's top-left in logical screen px, and its size.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FloatHome {
    pub origin: (f32, f32),
    pub size: (f32, f32),
}

/// Where a pane goes when it is shown again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Home {
    /// The last place it was docked. "Dock" on a floating pane goes here.
    pub docked: Option<DockedHome>,
    /// The last window it floated in.
    pub floating: Option<FloatHome>,
    /// Whether it was floating when it was last seen; [`Dock::show`] floats it again.
    pub floated: bool,
}

/// A dock as saved: the main area, each floating window and every pane's home.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DockSnapshot {
    pub area: DockAreaState,
    pub floats: Vec<FloatSnapshot>,
    pub homes: HashMap<String, Home>,
}

/// One floating window as saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FloatSnapshot {
    pub origin: (f32, f32),
    pub size: (f32, f32),
    pub area: DockAreaState,
}

/// Wraps a floating window's content: the app's key scope, so its shortcuts work from the window.
pub type FloatWrap = std::rc::Rc<dyn Fn(gpui_kit::AnyElement, &mut Window, &mut App) -> gpui_kit::AnyElement>;
/// Called with a floating window once it is open: the app makes it owned by its main window, say.
pub type FloatOpened = std::rc::Rc<dyn Fn(AnyWindowHandle, &mut App)>;

/// How a dock and its floating windows are made. `DockOptions::default()` is a plain dock.
#[derive(Clone)]
pub struct DockOptions {
    /// The dock is drawn in a hole window (`titanium::holes`) and holds holed panes ([`Pane::holed`]): no
    /// background behind them, and its floating windows are hole windows too.
    pub holes: bool,
    /// A floating window's size when its pane has never floated, and its smallest.
    pub float_size: (f32, f32),
    pub float_min: (f32, f32),
    pub float_wrap: Option<FloatWrap>,
    pub float_opened: Option<FloatOpened>,
}

impl Default for DockOptions {
    fn default() -> Self {
        DockOptions { holes: false, float_size: FLOAT_SIZE, float_min: (200., 140.), float_wrap: None, float_opened: None }
    }
}

/// What the dock reports: save the layout ([`Dock::dump`]) on `Changed`, debounced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockEvent {
    Changed,
}

/// Windows the user arranges: base's `DockArea` in Titanium's look, with floating windows and homes.
///
/// # Use when
/// Tool windows the user tabs together, splits and floats out (Lidar's Entities, Camera, Output; Apex's panes).
/// # Don't use when
/// A fixed pair of panes: use `SizedPane` and `Splitter`, or `VerticalSplit`.
/// # Example
/// ```ignore
/// let dock = cx.new(|cx| Dock::new("dock", window, cx));
/// dock.update(cx, |dock, cx| dock.area().update(cx, |area, cx| {
///     area.set_center(DockLayout::h_split().child(DockLayout::tabs().panel_view(pane(entities), cx), None), window, cx)
/// }));
/// ```
pub struct Dock {
    id: SharedString,
    area: Entity<DockArea>,
    /// The window the dock is drawn in; floating windows act on the dock through it.
    window: AnyWindowHandle,
    floats: Vec<Float>,
    /// Floating windows asked for and not open yet (a window opens asynchronously): the panes each will hold, so a
    /// pane on its way to a window still counts as shown and is not floated twice.
    opening: Vec<Opening>,
    opened: u64,
    homes: HashMap<String, Home>,
    options: DockOptions,
    /// The main area and every floating window refuse moves ([`Dock::set_locked`]).
    locked: bool,
    _subscriptions: Vec<Subscription>,
}

/// A floating window on its way: asked for, not open yet. Dropping it cancels the window.
struct Opening {
    serial: u64,
    panels: Vec<PanelId>,
    _adopting: Task<()>,
}

impl EventEmitter<DockEvent> for Dock {}

impl Dock {
    pub fn new(id: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_options(id, DockOptions::default(), window, cx)
    }

    /// A dock with holes, or floating windows the app sizes, owns or wraps.
    pub fn with_options(id: impl Into<SharedString>, options: DockOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = id.into();
        let skin = skin::Skin::new(id.clone(), cx.entity().downgrade(), false, options.holes);
        let area = cx.new(|cx| DockArea::new(id.clone(), None, window, cx).with_renderer(skin));
        let changed = cx.subscribe(&area, |dock, area, event, cx| {
            if matches!(event, gpui_kit::base::dock::DockEvent::LayoutChanged) {
                dock.note_places(&area, cx);
                cx.emit(DockEvent::Changed);
            }
        });
        Dock {
            id,
            area,
            window: window.window_handle(),
            floats: Vec::new(),
            opening: Vec::new(),
            opened: 0,
            homes: HashMap::new(),
            options,
            locked: false,
            _subscriptions: vec![changed],
        }
    }

    /// The main area: lay it out with `set_center` / `set_dock`, or drive it directly.
    pub fn area(&self) -> &Entity<DockArea> {
        &self.area
    }

    /// Locks the dock (an app's "Lock Window Positions"): no tab drags, drops or Float / Dock moves in the main area or
    /// in any floating window, now or opened later. The app's own calls still move panes.
    pub fn set_locked(&mut self, locked: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.locked = locked;
        self.area.update(cx, |area, cx| area.set_locked(locked, window, cx));
        for float in &self.floats {
            float.set_locked(locked, cx);
        }
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Where `name` goes when shown again, if it has been placed before.
    pub fn home(&self, name: &str) -> Option<&Home> {
        self.homes.get(name)
    }

    /// Whether the pane is in the dock or one of its floating windows.
    pub fn is_shown(&self, panel: PanelId, cx: &App) -> bool {
        self.area.read(cx).panel(panel).is_some() || self.floats.iter().any(|f| f.holds(panel, cx)) || self.is_opening(panel)
    }

    /// Whether the pane is going into a floating window that has not opened yet.
    fn is_opening(&self, panel: PanelId) -> bool {
        self.opening.iter().any(|o| o.panels.contains(&panel))
    }

    /// Shows `pane`: brings it forward if it is already shown, else puts it back where it was last (its home), else
    /// into the centre.
    pub fn show(&mut self, pane: Arc<dyn PanelView>, window: &mut Window, cx: &mut Context<Self>) {
        let id = pane.panel_id(cx);
        if self.area.read(cx).panel(id).is_some() {
            self.area.update(cx, |area, cx| area.select_panel(id, window, cx));
            return;
        }
        if let Some(float) = self.floats.iter().find(|f| f.holds(id, cx)) {
            float.bring_forward(id, cx);
            return;
        }
        if self.is_opening(id) {
            return;
        }
        let name = pane.panel_name(cx).to_owned();
        let home = self.homes.get(&name).cloned().unwrap_or_default();
        if home.floated {
            let at = home.floating.unwrap_or(FloatHome { origin: self.default_float_origin(window), size: self.options.float_size });
            self.open_float(vec![pane], at, cx);
            return;
        }
        self.dock_at(pane, home.docked.as_ref(), window, cx);
    }

    /// Puts a pane that isn't in the main area into it, at `home` if it can.
    fn dock_at(&mut self, pane: Arc<dyn PanelView>, home: Option<&DockedHome>, window: &mut Window, cx: &mut Context<Self>) {
        let id = pane.panel_id(cx);
        let placement = home.map_or(DockPlacement::Center, |h| h.placement);
        let target = home.and_then(|home| self.home_target(home, cx));
        self.area.update(cx, |area, cx| {
            let placement = if placement == DockPlacement::Center || area.has_dock(placement) { placement } else { DockPlacement::Center };
            area.add_panel_view(pane, placement, None, window, cx);
            if let Some(target) = target {
                area.move_panel(id, target, window, cx);
            }
            area.select_panel(id, window, cx);
        });
    }

    /// The tab group to go back into: the one the pane left if it is still there, else the group of a pane it used
    /// to share one with.
    fn home_target(&self, home: &DockedHome, cx: &App) -> Option<InsertTarget> {
        let area = self.area.read(cx);
        let tree = area.layout(home.placement)?;
        if let Some(node) = home.group.filter(|g| tree.find_node(*g).is_some()) {
            return Some(InsertTarget::Tabs { node, ix: Some(home.index), activate: true });
        }
        // The group is gone. A pane that had a group of its own gets one again beside the same pane.
        if let Some((anchor, side)) = &home.beside
            && let Some(node) = tree.panels().find(|p| area.panel(*p).is_some_and(|v| v.panel_name(cx) == anchor)).and_then(|p| tree.find_panel_node(p))
        {
            return Some(InsertTarget::Split { node, placement: *side, size: None });
        }
        // Else join a former neighbour, on the side of it the pane was on (`neighbours` is in tab order without the
        // pane, which sat at `index`).
        let (old, node, ix) = home.neighbours.iter().enumerate().find_map(|(old, name)| {
            let panel = tree.panels().find(|p| area.panel(*p).is_some_and(|v| v.panel_name(cx) == name))?;
            let node = tree.find_panel_node(panel)?;
            let PaneRef::Tabs { panels, .. } = tree.find_node(node)?.kind() else { return None };
            Some((old, node, panels.iter().position(|p| *p == panel)?))
        })?;
        Some(InsertTarget::Tabs { node, ix: Some(if old < home.index { ix + 1 } else { ix }), activate: true })
    }

    /// Moves a docked pane into a floating window whose top-left is `origin` (logical screen px), or near the dock's
    /// window when `None`.
    pub fn float(&mut self, panel: PanelId, origin: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.area.read(cx).panel(panel).cloned() else { return };
        let name = pane.panel_name(cx).to_owned();
        let size = self.homes.get(&name).and_then(|h| h.floating).map_or(self.options.float_size, |f| f.size);
        let origin = origin.map_or_else(|| self.default_float_origin(window), |p| (p.x.into(), p.y.into()));
        remove(&pane, &self.area, window, cx);
        self.open_float(vec![pane], FloatHome { origin, size }, cx);
    }

    /// Puts `panel` into the tab group holding `with` (a menu's "Dock as a tab of …"). A floating pane comes back first.
    pub fn dock_with(&mut self, panel: PanelId, with: PanelId, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(panel, window, cx, |area| area.layout_of(with).map(|node| InsertTarget::Tabs { node, ix: None, activate: true }));
    }

    /// Puts `panel` in a group of its own on `side` of the group holding `beside`.
    pub fn dock_beside(&mut self, panel: PanelId, beside: PanelId, side: Placement, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(panel, window, cx, |area| area.layout_of(beside).map(|node| InsertTarget::Split { node, placement: side, size: None }));
    }

    /// Puts `panel` in a group of its own along `side` of the whole centre, a fifth of it wide (or high).
    pub fn dock_to_edge(&mut self, panel: PanelId, side: Placement, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(panel, window, cx, |area| {
            let root = area.layout(DockPlacement::Center)?.root().id();
            let b = area.bounds();
            let extent = if matches!(side, Placement::Left | Placement::Right) { b.size.width } else { b.size.height };
            Some(InsertTarget::Split { node: root, placement: side, size: Some(extent * 0.2) })
        });
    }

    /// Moves `panel` to where `target` says in the main area's centre, bringing it in from a floating window first.
    fn move_to(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<Self>, target: impl FnOnce(&DockArea) -> Option<InsertTarget>) {
        if self.area.read(cx).panel(panel).is_none() {
            let Some(index) = self.floats.iter().position(|f| f.holds(panel, cx)) else { return };
            let Some(pane) = self.floats[index].take(panel, cx) else { return };
            if let Some(home) = self.homes.get_mut(pane.panel_name(cx)) {
                home.floated = false;
            }
            self.area.update(cx, |area, cx| area.add_panel_view(pane, DockPlacement::Center, None, window, cx));
            self.drop_empty_floats(cx);
        }
        let Some(target) = target(self.area.read(cx)) else { return };
        self.area.update(cx, |area, cx| area.move_panel(panel, target, window, cx));
    }

    /// Floats a docked pane in a window at `origin` (logical screen px) of `size` (a saved layout's floating rect).
    pub fn float_rect(&mut self, panel: PanelId, origin: (f32, f32), size: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.area.read(cx).panel(panel).cloned() else { return };
        remove(&pane, &self.area, window, cx);
        self.open_float(vec![pane], FloatHome { origin, size }, cx);
    }

    /// Closes a pane wherever it is (a menu's show/hide toggle); [`Dock::show`] puts it back.
    pub fn close(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.area.read(cx).panel(panel).cloned() {
            remove(&pane, &self.area, window, cx);
        } else {
            self.close_floating(panel, cx);
        }
    }

    /// Puts a floating pane back in the dock, where it was last docked.
    pub fn dock(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.floats.iter().position(|f| f.holds(panel, cx)) else { return };
        let Some(pane) = self.floats[index].take(panel, cx) else { return };
        let name = pane.panel_name(cx).to_owned();
        let home = self.homes.entry(name).or_default();
        home.floated = false;
        let docked = home.docked.clone();
        self.dock_at(pane, docked.as_ref(), window, cx);
        self.drop_empty_floats(cx);
    }

    /// Closes a floating pane (its window goes when it was the last); shown again, it floats there again.
    pub fn close_floating(&mut self, panel: PanelId, cx: &mut Context<Self>) {
        let Some(index) = self.floats.iter().position(|f| f.holds(panel, cx)) else { return };
        if self.floats[index].take(panel, cx).is_some() {
            self.drop_empty_floats(cx);
        }
    }

    fn default_float_origin(&self, window: &Window) -> (f32, f32) {
        let b = window.bounds();
        (f32::from(b.origin.x) + 80., f32::from(b.origin.y) + 80.)
    }

    fn open_float(&mut self, panes: Vec<Arc<dyn PanelView>>, at: FloatHome, cx: &mut Context<Self>) {
        for pane in &panes {
            let home = self.homes.entry(pane.panel_name(cx).to_owned()).or_default();
            home.floated = true;
            home.floating = Some(at);
        }
        let dock = cx.entity().downgrade();
        let panels = panes.iter().map(|p| p.panel_id(cx)).collect();
        let id = self.next_float_id();
        let opening = Float::open(id, dock, panes, at, &self.options, cx);
        self.adopt(panels, opening, "open", cx);
    }

    /// The element id of the next floating window.
    fn next_float_id(&mut self) -> SharedString {
        self.opened += 1;
        SharedString::from(format!("{}-float-{}", self.id, self.opened - 1))
    }

    /// Keeps the floating window once it is open, locked as the dock is, and says the layout changed. Until then
    /// `panels` count as shown.
    fn adopt(&mut self, panels: Vec<PanelId>, opening: Task<anyhow::Result<Float>>, doing: &'static str, cx: &mut Context<Self>) {
        let serial = self.opened;
        let adopting = cx.spawn(async move |dock, cx| {
            let opened = opening.await;
            let _ = dock.update(cx, |dock, cx| {
                dock.opening.retain(|o| o.serial != serial);
                match opened {
                    Ok(float) => {
                        float.set_locked(dock.locked, cx);
                        dock.floats.push(float);
                    }
                    Err(error) => report(&format!("titanium::dock: could not {doing} a floating window: {error:#}")),
                }
                cx.emit(DockEvent::Changed);
            });
        });
        self.opening.push(Opening { serial, panels, _adopting: adopting });
    }

    /// A floating window closed by its own close button: its panes close, remembering they floated there.
    pub(crate) fn float_closed(&mut self, window: AnyWindowHandle, at: FloatHome, names: Vec<String>, cx: &mut Context<Self>) {
        for name in names {
            let home = self.homes.entry(name).or_default();
            home.floated = true;
            home.floating = Some(at);
        }
        self.floats.retain(|f| f.window() != window);
        cx.emit(DockEvent::Changed);
    }

    fn drop_empty_floats(&mut self, cx: &mut Context<Self>) {
        let (empty, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.floats).into_iter().partition(|f| f.is_empty(cx));
        self.floats = kept;
        for float in empty {
            float.close(cx);
        }
        cx.emit(DockEvent::Changed);
    }

    /// Records where every docked pane is, so each one closed can be put back.
    fn note_places(&mut self, area: &Entity<DockArea>, cx: &App) {
        let area = area.read(cx);
        for placement in [DockPlacement::Center, DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom] {
            let Some(tree) = area.layout(placement) else { continue };
            note_node(tree.root(), placement, None, area, &mut self.homes, cx);
        }
    }

    /// The dock as saved: the main area, the floating windows and the homes.
    pub fn dump(&self, cx: &App) -> DockSnapshot {
        DockSnapshot {
            area: self.area.read(cx).dump(cx),
            floats: self.floats.iter().map(|f| f.dump(cx)).collect(),
            homes: self.homes.clone(),
        }
    }

    /// Restores a saved dock: its panes are rebuilt through base's `PanelRegistry`, as `DockArea::load` does.
    pub fn load(&mut self, snapshot: DockSnapshot, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.homes = snapshot.homes;
        self.area.update(cx, |area, cx| area.load(snapshot.area, window, cx))?;
        for float in std::mem::take(&mut self.floats) {
            float.close(cx);
        }
        // A window still on its way belongs to the layout being replaced.
        self.opening.clear();
        for saved in snapshot.floats {
            let at = FloatHome { origin: saved.origin, size: saved.size };
            let dock = cx.entity().downgrade();
            let id = self.next_float_id();
            let opening = Float::open_saved(id, dock, saved.area, at, &self.options, cx);
            self.adopt(Vec::new(), opening, "restore", cx);
        }
        Ok(())
    }

    /// The window the dock is drawn in.
    pub(crate) fn window(&self) -> AnyWindowHandle {
        self.window
    }
}

/// Records the homes of the panes under `node`. `beside` is, for a group, a pane of the group next to it in its split
/// and the side of that group this one is on.
fn note_node(node: &PaneNode, placement: DockPlacement, beside: Option<(String, Placement)>, area: &DockArea, homes: &mut HashMap<String, Home>, cx: &App) {
    let name_of = |panel: &PanelId| area.panel(*panel).map(|p| p.panel_name(cx).to_owned());
    match node.kind() {
        PaneRef::Tabs { panels, .. } => {
            let names: Vec<String> = panels.iter().filter_map(name_of).collect();
            let alone = names.len() == 1;
            for (index, name) in names.iter().enumerate() {
                let neighbours = names.iter().filter(|n| *n != name).cloned().collect();
                let home = homes.entry(name.clone()).or_default();
                let beside = if alone { beside.clone() } else { None };
                home.docked = Some(DockedHome { placement, group: Some(node.id()), index, neighbours, beside });
                home.floated = false;
            }
        }
        PaneRef::Split { axis, children, .. } => {
            let horizontal = axis == gpui_kit::Axis::Horizontal;
            for (i, child) in children.iter().enumerate() {
                // The child before it (it sits after that one), else the child after it.
                let next = if i > 0 { Some((&children[i - 1], true)) } else { children.get(1).map(|c| (c, false)) };
                let beside = next.and_then(|(other, after)| {
                    let side = match (horizontal, after) {
                        (true, true) => Placement::Right,
                        (true, false) => Placement::Left,
                        (false, true) => Placement::Bottom,
                        (false, false) => Placement::Top,
                    };
                    first_panel(other).and_then(|p| name_of(&p)).map(|anchor| (anchor, side))
                });
                note_node(child, placement, beside, area, homes, cx);
            }
        }
    }
}

/// The first pane under `node`, in tree order.
fn first_panel(node: &PaneNode) -> Option<PanelId> {
    match node.kind() {
        PaneRef::Tabs { panels, .. } => panels.first().copied(),
        PaneRef::Split { children, .. } => children.iter().find_map(first_panel),
    }
}

/// Takes `pane` out of `area`, by its concrete type when it is one of ours.
fn remove(pane: &Arc<dyn PanelView>, area: &Entity<DockArea>, window: &mut Window, cx: &mut App) {
    if let Some(handle) = PaneHandle::of(pane) {
        handle.0.remove_from(area, window, cx);
    }
}

/// The tab group a panel is in, in the centre.
trait LayoutOf {
    fn layout_of(&self, panel: PanelId) -> Option<NodeId>;
}

impl LayoutOf for DockArea {
    fn layout_of(&self, panel: PanelId) -> Option<NodeId> {
        self.layout(DockPlacement::Center)?.find_panel_node(panel)
    }
}

/// Runs `f` on the dock in the dock's own window, after the current update: a floating window's menu acts on the
/// main area, whose methods want the window it is drawn in.
pub(crate) fn in_dock_window(dock: WeakEntity<Dock>, cx: &mut App, f: impl FnOnce(&mut Dock, &mut Window, &mut Context<Dock>) + 'static) {
    cx.defer(move |cx| {
        let Some(entity) = dock.upgrade() else { return };
        let window = entity.read(cx).window();
        let _ = window.update(cx, |_, window, cx| entity.update(cx, |dock, cx| f(dock, window, cx)));
    });
}

/// A floating window that couldn't open: the dock has no log sink, so it goes to stderr (as a bad theme file does).
fn report(message: &str) {
    #[allow(clippy::print_stderr)]
    {
        eprintln!("{message}");
    }
}
