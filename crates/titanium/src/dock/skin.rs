//! Titanium's look on base's dock: each tab group is a [`TabStrip`] over its pane, dividers are Titanium's resize
//! handle, and a drop shows where it lands as the accent placeholder. Base attaches the dragging, dropping, focus and
//! keys to what this returns.
//!
//! A tab let go outside the main dock floats where it was let go.
//!
//! The frames carry a role and a label but aren't in Chase's tree: base needs the frame element itself back, and
//! `test_support` wraps it. The tabs are in the tree.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::ResizeHandleContext;
use gpui_kit::base::dock::{DockAreaRenderer, DockContext, DragPanel, DropIndicator, TabGroupContext, TabGroupRenderer};
use gpui_kit::{
    AnyElement, AnyView, App, Div, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window, div, point, px,
};

use gpui_kit::prelude::FluentBuilder as _;

use super::{Dock, PaneHandle, PanelId, in_dock_window};
use crate::menu::MenuEntry;
use crate::tabs::{DockMoves, Tab, TabEvent, TabStrip};
use crate::theme::Theme;
use crate::tokens::Radius;

/// The skin of one area: the main dock's, or a floating window's.
pub(crate) struct Skin {
    tabs: Rc<TabSkin>,
}

/// The tab groups' half of the skin.
pub(crate) struct TabSkin {
    id: SharedString,
    dock: WeakEntity<Dock>,
    /// A floating window's area: its tabs offer Dock rather than Float.
    floating: bool,
    /// Drawn in a hole window: no background behind a holed pane (the window's backdrop paints the base surface).
    holes: bool,
    /// The pane being dragged out of this area, from its first move until the button comes up.
    dragging: Rc<Cell<Option<PanelId>>>,
}

impl Skin {
    pub(crate) fn new(id: SharedString, dock: WeakEntity<Dock>, floating: bool, holes: bool) -> Rc<Skin> {
        Rc::new(Skin { tabs: Rc::new(TabSkin { id, dock, floating, holes, dragging: Rc::new(Cell::new(None)) }) })
    }
}

impl DockAreaRenderer for Skin {
    fn frame(&self, _: &mut Window, cx: &mut App) -> Stateful<Div> {
        let p = Theme::get(cx).palette;
        let skin = self.tabs.clone();
        let (moved, released) = (skin.dragging.clone(), skin.dragging.clone());
        let frame = div()
            .id(skin.id.clone())
            .role(gpui_kit::Role::Group)
            .aria_label("Windows")
            .when(!skin.holes, |f| f.bg(p.base.hsla()))
            .on_drag_move::<DragPanel>(move |e, _, cx| moved.set(Some(e.drag(cx).panel())))
            .on_mouse_up(MouseButton::Left, move |_, _, _| released.set(None));
        if skin.floating {
            return frame;
        }
        // A tab let go outside the dock floats where it was let go, its window's title bar under the pointer.
        frame.on_mouse_up_out(MouseButton::Left, move |e, window, cx| {
            let Some(panel) = skin.dragging.take() else { return };
            if !cx.has_active_drag() {
                return;
            }
            // "Out" is out of the frame's hitbox, which a tab strip occludes: only a release outside the area floats.
            let (inside, at) = (e.position, window.bounds().origin + e.position - point(px(40.), px(16.)));
            in_dock_window(skin.dock.clone(), cx, move |dock, window, cx| {
                if !dock.area().read(cx).bounds().contains(&inside) {
                    dock.float(panel, Some(at), window, cx);
                }
            });
        })
    }

    fn render_split_handle(&self, handle: &ResizeHandleContext, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        Some(crate::resize_handle::render(handle, window, cx))
    }

    fn render_dock(&self, _: &DockContext, content: AnyElement, _: &mut Window, _: &mut App) -> AnyElement {
        content
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        self.tabs.clone()
    }
}

impl TabGroupRenderer for TabSkin {
    fn frame(&self, group: &TabGroupContext, _: &mut Window, cx: &mut App) -> Stateful<Div> {
        let p = Theme::get(cx).palette;
        let shown = group.active_panel().map(|panel| title(panel, cx)).unwrap_or_default();
        div()
            .id(SharedString::from(format!("{}-group-{}", self.id, group.node().as_u64())))
            .role(gpui_kit::Role::Group)
            .aria_label(shown)
            // A docked pane is a plate like the work area's card: chamfered, with a zero-layout inset rim so panels
            // keep their exact pixel widths beside split handles. In a hole window the group stays square and unframed.
            .when(!self.holes, |f| {
                let rim = gpui_kit::BoxShadow {
                    color: crate::elevation::pane_rim(cx),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: true,
                };
                f.bg(p.card.hsla()).rounded(Radius::Md.px()).shadow(vec![rim]).overflow_hidden()
            })
    }

    fn content_frame(&self, group: &TabGroupContext, _: &mut Window, _: &mut App) -> Stateful<Div> {
        div().id(SharedString::from(format!("{}-content-{}", self.id, group.node().as_u64())))
    }

    fn render_tab_bar(&self, group: &TabGroupContext, _: &mut Window, cx: &mut App) -> AnyElement {
        // The strip shows the visible panes; its indices map back to the group's.
        let shown: Vec<usize> = group.panels().iter().enumerate().filter(|(_, p)| p.visible(cx)).map(|(i, _)| i).collect();
        // A lone pane that draws its own header has no strip.
        if let [only] = shown.as_slice()
            && PaneHandle::of(&group.panels()[*only]).is_some_and(|h| !h.tab_bar(cx))
        {
            return gpui_kit::Empty.into_any_element();
        }
        let tabs: Vec<Tab> = shown.iter().map(|&i| self.tab(group, i, cx)).collect();
        let drags = shown.iter().map(|&i| group.is_draggable().then(|| group.drag_panel(i, cx)).flatten()).collect();
        let selected = shown.iter().position(|&i| i == group.active_ix()).unwrap_or(0);
        let (events, ids, close) = (group.clone(), shown.clone(), self.closer(group));
        let panels: Vec<PanelId> = group.panels().iter().map(|p| p.panel_id(cx)).collect();
        TabStrip::new(SharedString::from(format!("{}-tabs-{}", self.id, group.node().as_u64())), "Windows", tabs, selected)
            .on_event(move |event, window, cx| match event {
                TabEvent::Select(i) => {
                    if let Some(&ix) = ids.get(i) {
                        events.select_tab(ix, window, cx);
                    }
                }
                TabEvent::Close(i) => {
                    if let Some(&panel) = ids.get(i).and_then(|&ix| panels.get(ix)) {
                        close(panel, window, cx);
                    }
                }
                TabEvent::Menu(_) | TabEvent::Keep(_) => {}
            })
            .dock(DockMoves { group: group.clone(), drags })
            .into_any_element()
    }

    fn render_active_panel(&self, panel: AnyView, group: &TabGroupContext, _: &mut Window, cx: &mut App) -> AnyElement {
        let p = Theme::get(cx).palette;
        // In a hole window the card is painted under each pane but a holed one, which the backdrop shows through.
        let holed = group.active_panel().and_then(PaneHandle::of).is_some_and(|h| h.holed(cx));
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .when(self.holes && !holed, |d| d.bg(p.card.hsla()))
            .child(panel)
            .into_any_element()
    }

    fn render_drop_indicator(&self, indicator: DropIndicator, _: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let p = Theme::get(cx).palette;
        let to = indicator.to();
        Some(
            div()
                .absolute()
                .left(to.origin().x)
                .top(to.origin().y)
                .w(to.size().width)
                .h(to.size().height)
                .rounded(Radius::Md.px())
                .border_2()
                .border_color(p.accent.hsla())
                .bg(p.accent.with_alpha(0.18).hsla())
                .into_any_element(),
        )
    }
}

impl TabSkin {
    /// Tab `ix` of `group`: the pane's own, with Float (or Dock) and Close after its menu.
    fn tab(&self, group: &TabGroupContext, ix: usize, cx: &App) -> Tab {
        let panel = &group.panels()[ix];
        let id = panel.panel_id(cx);
        let ours = PaneHandle::of(panel);
        let tab = ours.map_or_else(|| Tab::new(panel.panel_name(cx)), |h| h.tab(cx));
        // A floating window's pane is its group's last, which base won't close; the dock closes it (and the window).
        let closable = group.is_panel_closable(id, cx) || (self.floating && panel.closable(cx));
        let mut more = Vec::new();
        // Only our own panes move between windows: the dock can take one out of an area by its type. A locked group's
        // panes stay where they are (Lock Window Positions): no Float or Dock.
        if ours.is_some() && !group.is_locked() {
            let dock = self.dock.clone();
            more.push(if self.floating {
                MenuEntry::item("Dock", move |_, cx| in_dock_window(dock.clone(), cx, move |dock, window, cx| dock.dock(id, window, cx)))
            } else {
                MenuEntry::item("Float", move |_, cx| in_dock_window(dock.clone(), cx, move |dock, window, cx| dock.float(id, None, window, cx)))
            });
        }
        if closable {
            let close = self.closer(group);
            more.push(MenuEntry::item("Close", move |window, cx| close(id, window, cx)));
        }
        tab.closable(closable).more_menu(more)
    }
}

impl TabSkin {
    /// How a tab closes: through its group, or in a floating window through the dock.
    fn closer(&self, group: &TabGroupContext) -> Rc<dyn Fn(PanelId, &mut Window, &mut App)> {
        if self.floating {
            let dock = self.dock.clone();
            Rc::new(move |panel, _, cx| in_dock_window(dock.clone(), cx, move |dock, _, cx| dock.close_floating(panel, cx)))
        } else {
            let group = group.clone();
            Rc::new(move |panel, window, cx| group.close(panel, window, cx))
        }
    }
}

fn title(panel: &std::sync::Arc<dyn gpui_kit::base::dock::PanelView>, cx: &App) -> SharedString {
    PaneHandle::of(panel).map_or_else(|| SharedString::from(panel.panel_name(cx)), |h| h.tab(cx).title().clone())
}

