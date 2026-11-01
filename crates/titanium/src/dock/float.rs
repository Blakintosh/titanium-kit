//! A floating window: a tool window holding a small `DockArea` of its own, in the dock's skin. Its tabs reorder and
//! split within it; "Dock" on a tab puts that pane back in the main dock. Closing the window closes its panes, which
//! remember they floated there.

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription,
    WeakEntity, Window, div,
};

use super::{Dock, DockAreaState, DockLayout, DockPlacement, FloatHome, FloatSnapshot, PaneHandle, PanelId, PanelView, remove, skin::Skin};
use crate::theme::{Fg, Theme};
use crate::tokens::{Space, Text};

/// The smallest a floating window gets.
const MIN: (f32, f32) = (200., 140.);

/// One floating window, as the dock keeps it.
pub(crate) struct Float {
    window: AnyWindowHandle,
    view: Entity<FloatWindow>,
}

/// What a floating window draws: its title bar and its area.
pub(crate) struct FloatWindow {
    area: gpui_kit::Entity<super::DockArea>,
    /// Where the window is, as last drawn: what it saves, and where its panes float again when shown.
    at: FloatHome,
    _subscriptions: Vec<Subscription>,
}

/// What a floating window starts with.
enum Content {
    Panes(Vec<Arc<dyn PanelView>>),
    Saved(Box<DockAreaState>),
}

impl Float {
    pub(crate) fn open(id: SharedString, dock: WeakEntity<Dock>, panes: Vec<Arc<dyn PanelView>>, at: FloatHome, cx: &mut App) -> anyhow::Result<Float> {
        Self::open_with(id, dock, Content::Panes(panes), at, cx)
    }

    pub(crate) fn open_saved(id: SharedString, dock: WeakEntity<Dock>, state: DockAreaState, at: FloatHome, cx: &mut App) -> anyhow::Result<Float> {
        Self::open_with(id, dock, Content::Saved(Box::new(state)), at, cx)
    }

    fn open_with(id: SharedString, dock: WeakEntity<Dock>, content: Content, at: FloatHome, cx: &mut App) -> anyhow::Result<Float> {
        let title = match &content {
            Content::Panes(panes) => panes.first().map(|p| title_of(p, cx)).unwrap_or_default(),
            Content::Saved(_) => SharedString::default(),
        };
        let (window, view) = crate::tool_window::open_tool_window_at(title, at.size, MIN, Some(at.origin), cx, move |window, cx| {
            cx.new(|cx| FloatWindow::new(id, dock, content, at, window, cx))
        })?;
        Ok(Float { window, view })
    }

    pub(crate) fn window(&self) -> AnyWindowHandle {
        self.window
    }

    pub(crate) fn holds(&self, panel: PanelId, cx: &App) -> bool {
        self.view.read(cx).area.read(cx).panel(panel).is_some()
    }

    pub(crate) fn is_empty(&self, cx: &App) -> bool {
        self.view.read(cx).area.read(cx).is_empty(DockPlacement::Center, cx)
    }

    /// Takes `panel` out of this window, for the main dock to take in.
    pub(crate) fn take(&self, panel: PanelId, cx: &mut App) -> Option<Arc<dyn PanelView>> {
        let area = self.view.read(cx).area.clone();
        let pane = area.read(cx).panel(panel).cloned()?;
        let taken = pane.clone();
        self.window.update(cx, move |_, window, cx| remove(&taken, &area, window, cx)).ok()?;
        Some(pane)
    }

    /// Raises the window with `panel`'s tab chosen.
    pub(crate) fn bring_forward(&self, panel: PanelId, cx: &mut App) {
        let area = self.view.read(cx).area.clone();
        let _ = self.window.update(cx, move |_, window, cx| {
            window.activate_window();
            area.update(cx, |area, cx| area.select_panel(panel, window, cx));
        });
    }

    pub(crate) fn close(&self, cx: &mut App) {
        let _ = self.window.update(cx, |_, window, _| window.remove_window());
    }

    pub(crate) fn dump(&self, cx: &App) -> FloatSnapshot {
        let view = self.view.read(cx);
        FloatSnapshot { origin: view.at.origin, size: view.at.size, area: view.area.read(cx).dump(cx) }
    }
}

impl FloatWindow {
    fn new(id: SharedString, dock: WeakEntity<Dock>, content: Content, at: FloatHome, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let skin = Skin::new(id.clone(), dock.clone(), true);
        let area = cx.new(|cx| super::DockArea::new(id, None, window, cx).with_renderer(skin));
        match content {
            Content::Panes(panes) => {
                let layout = panes.into_iter().fold(DockLayout::tabs(), |layout, pane| layout.panel_view(pane, cx));
                area.update(cx, |area, cx| area.set_center(layout, window, cx));
            }
            Content::Saved(state) => {
                if let Err(error) = area.update(cx, |area, cx| area.load(*state, window, cx)) {
                    super::report(&format!("titanium::dock: a floating window's saved layout didn't load: {error:#}"));
                }
            }
        }
        // Its last tab closed: the window goes.
        let emptied = cx.subscribe_in(&area, window, {
            let dock = dock.clone();
            move |this: &mut FloatWindow, area, event, window, cx| {
                if !matches!(event, gpui_kit::base::dock::DockEvent::LayoutChanged) || !area.read(cx).is_empty(DockPlacement::Center, cx) {
                    return;
                }
                let (handle, at) = (window.window_handle(), this.at);
                window.remove_window();
                super::in_dock_window(dock.clone(), cx, move |dock, _, cx| dock.float_closed(handle, at, Vec::new(), cx));
            }
        });
        // Closed from its title bar: its panes close too, remembering they floated here.
        let (closing, this) = (area.clone(), cx.entity().downgrade());
        window.on_window_should_close(cx, move |window, cx| {
            let at = this.upgrade().map(|t| t.read(cx).at);
            let names: Vec<String> = {
                let area = closing.read(cx);
                area.layout(DockPlacement::Center).map(|t| t.panels().filter_map(|p| area.panel(p)).map(|p| p.panel_name(cx).to_owned()).collect()).unwrap_or_default()
            };
            // Displacing the layout tells each pane it was removed.
            closing.update(cx, |area, cx| area.set_center(DockLayout::tabs(), window, cx));
            if let Some(at) = at {
                let handle = window.window_handle();
                super::in_dock_window(dock.clone(), cx, move |dock, _, cx| dock.float_closed(handle, at, names, cx));
            }
            true
        });
        FloatWindow { area, at, _subscriptions: vec![emptied] }
    }

    /// The shown pane's title, for the title bar.
    fn title(&self, cx: &App) -> SharedString {
        let area = self.area.read(cx);
        let Some(tree) = area.layout(DockPlacement::Center) else { return SharedString::default() };
        let mut shown = None;
        tree.root().walk(&mut |node| {
            if shown.is_none()
                && let gpui_kit::base::dock::PaneRef::Tabs { panels, active_ix, .. } = node.kind()
            {
                shown = panels.get(active_ix).copied();
            }
        });
        shown.and_then(|p| area.panel(p)).map(|p| title_of(p, cx)).unwrap_or_default()
    }
}

/// A pane's title: its tab's, or base's name for a pane that isn't ours.
fn title_of(pane: &Arc<dyn PanelView>, cx: &App) -> SharedString {
    PaneHandle::of(pane).map_or_else(|| SharedString::from(pane.panel_name(cx)), |h| h.tab(cx).title().clone())
}

impl Render for FloatWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let b = window.bounds();
        self.at = FloatHome { origin: (b.origin.x.into(), b.origin.y.into()), size: (b.size.width.into(), b.size.height.into()) };
        let p = Theme::get(cx).palette;
        let title = self.title(cx);
        let content = div()
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .pl(gpui_kit::px(2.))
            .child(crate::mark::mark(crate::mark::MarkSize::Small, cx))
            .child(crate::primitives::text(Text::Caption, title).fg(Fg::Muted));
        let bar = crate::shell::classic_bar(p, content, window, cx);
        div().size_full().flex().flex_col().bg(p.base.hsla()).text_color(p.fg.hsla()).child(bar).child(div().flex_1().min_h_0().flex().child(self.area.clone()))
    }
}
