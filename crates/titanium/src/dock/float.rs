//! A floating window: a tool window holding a small `DockArea` of its own, in the dock's skin. Its tabs reorder and
//! split within it; "Dock" on a tab puts that pane back in the main dock. Closing the window closes its panes, which
//! remember they floated there.

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Task,
    WeakEntity, Window, div,
};

use super::{Dock, DockAreaState, DockLayout, DockOptions, DockPlacement, FloatHome, FloatSnapshot, FloatWrap, PaneHandle, PanelId, PanelView, remove, skin::Skin};
use gpui_kit::prelude::FluentBuilder as _;
use crate::theme::{Fg, Theme};
use crate::tokens::{Space, Text};

/// One floating window, as the dock keeps it.
pub(crate) struct Float {
    window: AnyWindowHandle,
    view: Entity<FloatWindow>,
}

/// What a floating window draws: its title bar and its area.
pub(crate) struct FloatWindow {
    area: gpui_kit::Entity<super::DockArea>,
    /// In a hole window: no background of its own (the backdrop paints it around the holes).
    holes: bool,
    wrap: Option<FloatWrap>,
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
    /// Opens the window; the task resolves once it is open (windows open asynchronously), and dropping it cancels it.
    pub(crate) fn open(
        id: SharedString,
        dock: WeakEntity<Dock>,
        panes: Vec<Arc<dyn PanelView>>,
        at: FloatHome,
        options: &DockOptions,
        cx: &mut App,
    ) -> Task<anyhow::Result<Float>> {
        Self::open_with(id, dock, Content::Panes(panes), at, options, cx)
    }

    pub(crate) fn open_saved(
        id: SharedString,
        dock: WeakEntity<Dock>,
        state: DockAreaState,
        at: FloatHome,
        options: &DockOptions,
        cx: &mut App,
    ) -> Task<anyhow::Result<Float>> {
        Self::open_with(id, dock, Content::Saved(Box::new(state)), at, options, cx)
    }

    fn open_with(id: SharedString, dock: WeakEntity<Dock>, content: Content, at: FloatHome, options: &DockOptions, cx: &mut App) -> Task<anyhow::Result<Float>> {
        let title = match &content {
            Content::Panes(panes) => panes.first().map(|p| title_of(p, cx)).unwrap_or_default(),
            Content::Saved(_) => SharedString::default(),
        };
        let (holes, wrap) = (options.holes, options.float_wrap.clone());
        let build = move |window: &mut Window, cx: &mut App| cx.new(|cx| FloatWindow::new(id, dock, content, at, holes, wrap, window, cx));
        let opening = if holes {
            // A hole window, at the place it had (or centred), with the pane's viewport showing through.
            let placement = crate::shell::WindowPlacement {
                width: f64::from(at.size.0),
                height: f64::from(at.size.1),
                x: f64::from(at.origin.0),
                y: f64::from(at.origin.1),
                maximized: false,
            };
            let mut options_w = crate::holes::hole_tool_window_options(Some(placement), at.size, options.float_min, (60., 12.), cx);
            if let Some(bar) = options_w.titlebar.as_mut() {
                bar.title = Some(title);
            }
            crate::holes::open_hole_window(options_w, cx, build)
        } else {
            crate::tool_window::open_tool_window_at(title, at.size, options.float_min, Some(at.origin), cx, build)
        };
        let opened = options.float_opened.clone();
        cx.spawn(async move |cx| {
            let (window, view) = opening.await?;
            if let Some(opened) = opened {
                cx.update(|cx| opened(window, cx));
            }
            Ok(Float { window, view })
        })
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

    /// Locks or unlocks this window's area, as the main one is.
    pub(crate) fn set_locked(&self, locked: bool, cx: &mut App) {
        let area = self.view.read(cx).area.clone();
        if area.read(cx).is_locked() == locked {
            return;
        }
        let _ = self.window.update(cx, move |_, window, cx| area.update(cx, |area, cx| area.set_locked(locked, window, cx)));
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
    #[allow(clippy::too_many_arguments)] // what the window holds and how it is drawn, all fixed when it opens
    fn new(
        id: SharedString,
        dock: WeakEntity<Dock>,
        content: Content,
        at: FloatHome,
        holes: bool,
        wrap: Option<FloatWrap>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let skin = Skin::new(id.clone(), dock.clone(), true, holes);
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
        FloatWindow { area, holes, wrap, at, _subscriptions: vec![emptied] }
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
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .when(!self.holes, |d| d.bg(p.base.hsla()))
            .text_color(p.fg.hsla())
            .child(bar)
            .child(div().flex_1().min_h_0().flex().child(self.area.clone()))
            .into_any_element();
        match &self.wrap {
            Some(wrap) => wrap(body, window, cx),
            None => body,
        }
    }
}
