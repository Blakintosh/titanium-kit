//! The dock in a headless window: tabs dragged between tab groups, before a tab, beside a group and out to float,
//! a locked dock, closed panes shown again in their homes, and a saved dock. Each drag goes through GPUI's own
//! pointer dispatch (a frame between moves).
#![allow(clippy::expect_used, clippy::panic)] // a failed setup should stop the test with its reason

use std::rc::Rc;
use std::cell::RefCell;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window, div, point, px, size,
};
use titanium::dock::{Dock, DockLayout, DockPlacement, NodeId, Pane, Panel, PanelEvent, PanelView, pane};
use titanium::tabs::Tab;
use titanium::theme::ThemeId;

struct TestPane {
    name: &'static str,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for TestPane {}

impl Focusable for TestPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TestPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.name)
    }
}

impl Panel for TestPane {
    fn panel_name(&self) -> &'static str {
        self.name
    }
}

impl Pane for TestPane {
    fn tab(&self, _: &App) -> Tab {
        Tab::new(self.name)
    }
}

struct Host {
    dock: Entity<Dock>,
    entities: Vec<Entity<TestPane>>,
    panes: Vec<Arc<dyn PanelView>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The dock fills the left 900 x 400 of a 1300 x 500 window; the rest is "outside".
        div().w(px(1300.)).h(px(500.)).child(div().flex().w(px(900.)).h(px(400.)).child(self.dock.read(cx).area().clone()))
    }
}

/// Camera | XY | Entities, Textures.
fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Host>) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let host = Rc::new(RefCell::new(None));
    let keep = host.clone();
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(1300.), px(500.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |window, cx| {
                let entity = cx.new(|cx| {
                    let entities: Vec<Entity<TestPane>> =
                        ["Camera", "XY", "Entities", "Textures"].into_iter().map(|name| cx.new(|cx| TestPane { name, focus: cx.focus_handle() })).collect();
                    let panes: Vec<Arc<dyn PanelView>> = entities.iter().cloned().map(pane).collect();
                    let dock = cx.new(|cx| Dock::new("dock", window, cx));
                    let layout = DockLayout::h_split()
                        .child(DockLayout::tabs().panel_view(panes[0].clone(), cx), Some(px(360.)))
                        .child(DockLayout::tabs().panel_view(panes[1].clone(), cx), Some(px(270.)))
                        .child(DockLayout::tabs().panel_view(panes[2].clone(), cx).panel_view(panes[3].clone(), cx), None);
                    dock.update(cx, |dock, cx| dock.area().update(cx, |area, cx| area.set_center(layout, window, cx)));
                    Host { dock, entities, panes }
                });
                *keep.borrow_mut() = Some(entity.clone());
                entity
            },
        )
        .expect("open test window");
        window
    });
    let entity = host.borrow().clone().expect("host");
    (window, entity)
}

/// The centre's tab groups in tree order, each with its panes' names.
fn groups(host: &Entity<Host>, cx: &App) -> Vec<(NodeId, Vec<&'static str>)> {
    let dock = host.read(cx).dock.read(cx);
    let area = dock.area().read(cx);
    let mut out = Vec::new();
    if let Some(tree) = area.layout(DockPlacement::Center) {
        tree.root().walk(&mut |node| {
            if let titanium::dock::PaneRef::Tabs { panels, .. } = node.kind() {
                out.push((node.id(), panels.iter().filter_map(|p| area.panel(*p)).map(|p| p.panel_name(cx)).collect()));
            }
        });
    }
    out
}

fn names(host: &Entity<Host>, cx: &App) -> Vec<Vec<&'static str>> {
    groups(host, cx).into_iter().map(|(_, n)| n).collect()
}

fn strip(node: NodeId) -> String {
    format!("dock-tabs-{}", node.as_u64())
}

fn content(node: NodeId) -> String {
    format!("dock-content-{}", node.as_u64())
}

#[gpui_kit::test]
fn the_dock_draws_its_groups_with_their_tabs(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let g = groups(&host, cx);
        assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities", "Textures"]]);
        assert_eq!(window.within(strip(g[2].0)).find(("tab", 1usize)).label(), Some("Textures"));
        let width: f32 = window.find(content(g[0].0)).bounds().size.width.into();
        assert!((width - 360.).abs() < 2., "Camera keeps its 360 px: {width}");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_tab_dropped_in_another_groups_middle_joins_its_tabs(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let g = groups(&host, cx);
        let from = window.within(strip(g[2].0)).find(("tab", 1usize)).bounds().center();
        let to = window.find(content(g[0].0)).bounds().center();
        window.drag(from, to, cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera", "Textures"], vec!["XY"], vec!["Entities"]]));
}

#[gpui_kit::test]
fn a_tab_dropped_on_another_tab_goes_before_it(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let g = groups(&host, cx);
        let from = window.within(strip(g[1].0)).find(("tab", 0usize)).bounds().center();
        let to = window.within(strip(g[2].0)).find(("tab", 0usize)).bounds().center();
        window.drag(from, to, cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY", "Entities", "Textures"]], "the emptied group is gone"));
}

#[gpui_kit::test]
fn a_tab_dropped_on_a_groups_side_splits_it(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let g = groups(&host, cx);
        let from = window.within(strip(g[2].0)).find(("tab", 1usize)).bounds().center();
        let middle = window.find(content(g[1].0)).bounds();
        window.drag(from, point(middle.center().x, middle.bottom() - px(20.)), cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Textures"], vec!["Entities"]], "XY over Textures"));
}

#[gpui_kit::test]
fn a_tab_let_go_outside_the_dock_floats(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let g = groups(&host, cx);
        let from = window.within(strip(g[2].0)).find(("tab", 1usize)).bounds().center();
        window.drag(from, point(px(1050.), px(300.)), cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities"]]);
        let dock = host.read(cx).dock.read(cx);
        let textures = host.read(cx).panes[3].panel_id(cx);
        assert!(dock.is_shown(textures, cx), "Textures is in a floating window");
        let home = dock.home("Textures").expect("a home");
        assert!(home.floated);
        assert_eq!(home.docked.as_ref().map(|d| d.neighbours.clone()), Some(vec!["Entities".to_owned()]), "it remembers where it was docked");
    });
}

#[gpui_kit::test]
fn a_floated_pane_docks_back_where_it_was(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let textures = cx.update(|cx| host.read(cx).panes[3].panel_id(cx));
    cx.update_window(window, |_, window, cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.float(textures, None, window, cx));
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.dock(textures, window, cx));
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities", "Textures"]]));
}

#[gpui_kit::test]
fn a_locked_dock_does_not_drag_tabs(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.area().update(cx, |area, cx| area.set_locked(true, window, cx)));
        window.render_frame(cx);
        let g = groups(&host, cx);
        let from = window.within(strip(g[2].0)).find(("tab", 1usize)).bounds().center();
        window.drag(from, window.find(content(g[0].0)).bounds().center(), cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities", "Textures"]]));
}

#[gpui_kit::test]
fn a_closed_pane_shown_again_goes_back_to_its_group(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let g = groups(&host, cx);
        // The close mark shows on hover.
        window.within(strip(g[2].0)).hover(("tab", 1usize), cx);
        window.within(strip(g[2].0)).click(("tab-close", 1usize), cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities"]], "Textures closed"));
    cx.update_window(window, |_, window, cx| {
        let textures = host.read(cx).panes[3].clone();
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.show(textures, window, cx));
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities", "Textures"]]));
}

#[gpui_kit::test]
fn a_pane_whose_group_is_gone_goes_back_beside_its_old_neighbour(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let textures = cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let (textures, entities) = (host.read(cx).panes[3].clone(), host.read(cx).panes[2].panel_id(cx));
        let textures_entity = host.read(cx).entities[3].clone();
        let dock = host.read(cx).dock.clone();
        let camera_group = groups(&host, cx)[0].0;
        dock.update(cx, |dock, cx| {
            dock.area().update(cx, |area, cx| {
                // Textures closes; then Entities moves in with Camera, so Textures' group goes.
                area.remove_panel(textures_entity, window, cx);
                area.move_panel(entities, titanium::dock::InsertTarget::Tabs { node: camera_group, ix: None, activate: true }, window, cx);
            });
        });
        textures
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera", "Entities"], vec!["XY"]]));
    cx.update_window(window, |_, window, cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.show(textures, window, cx));
    })
    .expect("window");
    cx.run_until_parked();
    // It was after Entities, so it goes after Entities.
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera", "Entities", "Textures"], vec!["XY"]]));
}

#[gpui_kit::test]
fn a_saved_dock_keeps_its_homes(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let snapshot = host.read(cx).dock.read(cx).dump(cx);
        let json = serde_json::to_string(&snapshot).expect("serialise");
        let back: titanium::dock::DockSnapshot = serde_json::from_str(&json).expect("deserialise");
        let home = back.homes.get("Textures").expect("Textures' home");
        let docked = home.docked.as_ref().expect("docked");
        assert_eq!((docked.index, docked.neighbours.clone()), (1, vec!["Entities".to_owned()]));
        assert!(docked.group.is_none(), "a group id means nothing after a restart");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_pane_closed_while_floating_floats_again_when_shown(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let (textures, id) = cx.update(|cx| (host.read(cx).panes[3].clone(), host.read(cx).panes[3].panel_id(cx)));
    cx.update_window(window, |_, window, cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.float(id, None, window, cx));
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.close_floating(id, cx));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let dock = host.read(cx).dock.read(cx);
        assert!(!dock.is_shown(id, cx), "closed");
        assert!(dock.home("Textures").is_some_and(|h| h.floated), "remembers it floated");
    });
    cx.update_window(window, |_, window, cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.show(textures, window, cx));
    })
    .expect("window");
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(host.read(cx).dock.read(cx).is_shown(id, cx), "floating again");
        assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities"]], "not in the main dock");
    });
}

/// Runs `f` on the dock in its window, then lets the dock's work finish.
fn on_dock(cx: &mut TestAppContext, window: AnyWindowHandle, host: &Entity<Host>, f: impl FnOnce(&mut Dock, &mut Window, &mut Context<Dock>)) {
    cx.update_window(window, |_, window, cx| {
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |dock, cx| f(dock, window, cx));
    })
    .expect("window");
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_pane_docks_along_an_edge_of_the_whole_dock(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let textures = cx.update(|cx| host.read(cx).panes[3].panel_id(cx));
    on_dock(cx, window, &host, |dock, window, cx| dock.dock_to_edge(textures, titanium::dock::Placement::Left, window, cx));
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Textures"], vec!["Camera"], vec!["XY"], vec!["Entities"]]));
}

#[gpui_kit::test]
fn a_pane_docks_beside_another_or_as_its_tab(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let (camera, xy, textures) = cx.update(|cx| (host.read(cx).panes[0].panel_id(cx), host.read(cx).panes[1].panel_id(cx), host.read(cx).panes[3].panel_id(cx)));
    on_dock(cx, window, &host, |dock, window, cx| dock.dock_beside(textures, camera, titanium::dock::Placement::Bottom, window, cx));
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["Textures"], vec!["XY"], vec!["Entities"]], "Camera over Textures"));
    on_dock(cx, window, &host, |dock, window, cx| dock.dock_with(textures, xy, window, cx));
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY", "Textures"], vec!["Entities"]]));
}

#[gpui_kit::test]
fn a_pane_that_had_a_group_of_its_own_gets_one_again_beside_the_same_pane(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let (xy_entity, xy) = cx.update(|cx| (host.read(cx).entities[1].clone(), host.read(cx).panes[1].clone()));
    on_dock(cx, window, &host, |dock, window, cx| dock.area().update(cx, |area, cx| area.remove_panel(xy_entity, window, cx)));
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["Entities", "Textures"]], "XY's group went with it"));
    on_dock(cx, window, &host, |dock, window, cx| dock.show(xy, window, cx));
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities", "Textures"]], "right of Camera again"));
}

#[gpui_kit::test]
fn a_pane_closed_by_id_comes_back_with_show(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let (pane, id) = cx.update(|cx| (host.read(cx).panes[3].clone(), host.read(cx).panes[3].panel_id(cx)));
    on_dock(cx, window, &host, |dock, window, cx| dock.close(id, window, cx));
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities"]]));
    on_dock(cx, window, &host, |dock, window, cx| dock.show(pane.clone(), window, cx));
    cx.update(|cx| assert_eq!(names(&host, cx), vec![vec!["Camera"], vec!["XY"], vec!["Entities", "Textures"]]));
}

#[gpui_kit::test]
fn a_pane_floats_at_a_given_rect(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let id = cx.update(|cx| host.read(cx).panes[3].panel_id(cx));
    on_dock(cx, window, &host, |dock, window, cx| dock.float_rect(id, (300., 200.), (500., 300.), window, cx));
    cx.update(|cx| {
        let dock = host.read(cx).dock.read(cx);
        assert!(dock.is_shown(id, cx));
        let home = dock.home("Textures").expect("home");
        assert!(home.floated);
        assert_eq!(home.floating.map(|f| f.size), Some((500., 300.)));
    });
}

#[gpui_kit::test]
fn a_docks_options_size_its_floating_windows_and_hand_them_to_the_app(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let opened: Rc<RefCell<Vec<AnyWindowHandle>>> = Rc::default();
    let seen = opened.clone();
    // A second dock in the same window, with options; it takes Textures from the first.
    let (dock, id) = cx
        .update_window(window, |_, window, cx| {
            let options = titanium::dock::DockOptions {
                float_size: (500., 320.),
                float_opened: Some(Rc::new(move |w, _| seen.borrow_mut().push(w))),
                ..Default::default()
            };
            let pane = host.read(cx).panes[3].clone();
            let id = pane.panel_id(cx);
            let entity = host.read(cx).entities[3].clone();
            let first = host.read(cx).dock.clone();
            first.update(cx, |d, cx| d.area().update(cx, |a, cx| a.remove_panel(entity, window, cx)));
            let dock = cx.new(|cx| Dock::with_options("dock2", options, window, cx));
            dock.update(cx, |d, cx| d.area().update(cx, |a, cx| a.set_center(DockLayout::tabs().panel_view(pane, cx), window, cx)));
            (dock, id)
        })
        .expect("window");
    cx.update_window(window, |_, window, cx| dock.update(cx, |d, cx| d.float(id, None, window, cx))).expect("window");
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(opened.borrow().len(), 1, "the app saw its window open");
        assert_eq!(dock.read(cx).home("Textures").and_then(|h| h.floating).map(|f| f.size), Some((500., 320.)));
    });
}

#[gpui_kit::test]
fn a_locked_dock_locks_its_area_and_stays_locked_after_a_pane_floats(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    let id = cx.update(|cx| host.read(cx).panes[3].panel_id(cx));
    on_dock(cx, window, &host, |dock, window, cx| dock.set_locked(true, window, cx));
    cx.update(|cx| {
        let dock = host.read(cx).dock.read(cx);
        assert!(dock.is_locked() && dock.area().read(cx).is_locked(), "the main area is locked");
    });
    // The app's own calls still move panes; the floating window opens locked, and unlocking reaches it.
    on_dock(cx, window, &host, |dock, window, cx| dock.float_rect(id, (300., 200.), (500., 300.), window, cx));
    cx.update(|cx| assert!(host.read(cx).dock.read(cx).is_shown(id, cx), "Textures floats"));
    on_dock(cx, window, &host, |dock, window, cx| dock.set_locked(false, window, cx));
    cx.update(|cx| {
        let dock = host.read(cx).dock.read(cx);
        assert!(!dock.is_locked() && !dock.area().read(cx).is_locked(), "unlocked again");
    });
}

/// A pane that draws its own header, as Apex's preview does.
struct HeaderPane {
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for HeaderPane {}

impl Focusable for HeaderPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for HeaderPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child("Preview")
    }
}

impl Panel for HeaderPane {
    fn panel_name(&self) -> &'static str {
        "Preview"
    }
}

impl Pane for HeaderPane {
    fn tab(&self, _: &App) -> Tab {
        Tab::new("Preview")
    }
    fn tab_bar(&self, _: &App) -> bool {
        false
    }
}

#[gpui_kit::test]
fn a_lone_pane_that_draws_its_own_header_has_no_tab_strip(cx: &mut TestAppContext) {
    let (window, host) = open(cx);
    cx.update_window(window, |_, window, cx| {
        let header = pane(cx.new(|cx| HeaderPane { focus: cx.focus_handle() }));
        let dock = host.read(cx).dock.clone();
        dock.update(cx, |d, cx| d.area().update(cx, |a, cx| a.set_center(DockLayout::tabs().panel_view(header, cx), window, cx)));
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let (node, _) = groups(&host, cx)[0].clone();
        assert!(window.try_find(content(node)).is_some(), "the pane is drawn");
        assert!(window.try_find(strip(node)).is_none(), "with no strip above it");
    })
    .expect("window");
}
