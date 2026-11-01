//! The dock's story: a Radiant-like layout the gallery (and `chase drag`) can rearrange, float and close, with a
//! button to show each closed pane again (it goes back to its home).

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window,
    px,
};

use super::{Dock, DockLayout, Pane, Panel, PanelEvent, PanelView, pane};
use crate::button::Button;
use crate::primitives::{hstack, text, vstack};
use crate::story::{Stories, Story};
use crate::tabs::Tab;
use crate::theme::Fg;
use crate::tokens::{Space, Text};

pub(crate) fn stories() -> Stories {
    vec![Story { name: "shell/dock", render: dock_story }]
}

/// A pane that shows its name.
struct DemoPane {
    name: &'static str,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for DemoPane {}

impl Focusable for DemoPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DemoPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        vstack().grow().pad(Space::S4).child(text(Text::Body, self.name))
    }
}

impl Panel for DemoPane {
    fn panel_name(&self) -> &'static str {
        self.name
    }
    // The viewport can't be closed, as in Radiant.
    fn closable(&self, _: &App) -> bool {
        self.name != "Camera"
    }
}

impl Pane for DemoPane {
    fn tab(&self, _: &App) -> Tab {
        Tab::new(self.name)
    }
}

const NAMES: [&str; 6] = ["Camera", "XY", "Front", "Entities", "Textures", "Console"];

struct DockDemo {
    dock: Entity<Dock>,
    panes: Vec<Arc<dyn PanelView>>,
}

fn demo(window: &mut Window, cx: &mut Context<DockDemo>) -> DockDemo {
    let panes: Vec<Arc<dyn PanelView>> = NAMES.iter().map(|name| pane(cx.new(|cx| DemoPane { name, focus: cx.focus_handle() }))).collect();
    let dock = cx.new(|cx| Dock::new("story-dock", window, cx));
    let p = |i: usize| panes[i].clone();
    let layout = DockLayout::h_split()
        .child(DockLayout::tabs().panel_view(p(0), cx), Some(px(330.)))
        .child(DockLayout::tabs().panel_view(p(1), cx).panel_view(p(2), cx), Some(px(250.)))
        .child(
            DockLayout::v_split()
                .child(DockLayout::tabs().panel_view(p(3), cx).panel_view(p(4), cx), Some(px(250.)))
                .child(DockLayout::tabs().panel_view(p(5), cx), None),
            None,
        );
    dock.update(cx, |dock, cx| dock.area().update(cx, |area, cx| area.set_center(layout, window, cx)));
    cx.observe(&dock, |_, _, cx| cx.notify()).detach();
    cx.subscribe(&dock, |_, _, _: &super::DockEvent, cx| cx.notify()).detach();
    DockDemo { dock, panes }
}

impl Render for DockDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons: Vec<AnyElement> = self
            .panes
            .iter()
            .filter(|p| !self.dock.read(cx).is_shown(p.panel_id(cx), cx))
            .cloned()
            .map(|pane| {
                let (name, dock) = (pane.panel_name(cx), self.dock.clone());
                Button::new(gpui_kit::SharedString::from(format!("show-{name}")), format!("Show {name}"))
                    .on_click(move |_, window, cx| dock.update(cx, |dock, cx| dock.show(pane.clone(), window, cx)))
                    .into_any_element()
            })
            .collect();
        let note = if buttons.is_empty() { "Every pane is shown. Drag a tab out of the dock to float it." } else { "Closed panes go back where they were:" };
        vstack()
            .grow()
            .gap(Space::S3)
            .child(hstack().grow().child(self.dock.read(cx).area().clone()))
            .child(hstack().gap(Space::S2).child(text(Text::Caption, note).fg(Fg::Muted)).children(buttons))
    }
}

fn dock_story(window: &mut Window, cx: &mut App) -> AnyElement {
    window.use_keyed_state("story-dock", cx, demo).into_any_element()
}
