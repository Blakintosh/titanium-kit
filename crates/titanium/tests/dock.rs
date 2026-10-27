//! The dock view in a headless window: tabs dragged between areas, beside them, along the dock's edge and out to
//! float, and splitters dragged. Each drag goes through GPUI's own pointer dispatch (a frame between moves).
#![allow(clippy::expect_used, clippy::panic)] // a failed setup should stop the test with its reason

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, point, px, size,
};
use titanium::dock::{Area, Axis, DockNode, Split};
use titanium::prelude::*;
use titanium::theme::ThemeId;

struct Host {
    tree: DockTree,
    locked: bool,
    seen: Rc<RefCell<Vec<DockEvent>>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let seen = self.seen.clone();
        // The dock fills the left 900 x 400 of a 1300 x 500 window; the rest is "outside".
        div().w(px(1300.)).h(px(500.)).child(
            div().w(px(900.)).h(px(400.)).child(
                DockView::new(
                    "dock",
                    &self.tree,
                    |pane| Tab::new(pane.clone()),
                    |pane, _, _| div().size_full().child(pane.clone()).into_any_element(),
                )
                .locked(self.locked)
                .on_event(move |event, _, cx| {
                    seen.borrow_mut().push(event.clone());
                    me.update(cx, |host, cx| {
                        host.tree.apply(&event);
                        cx.notify();
                    });
                }),
            ),
        )
    }
}

fn area(id: u32, panes: &[&str]) -> DockNode {
    DockNode::Area(Area { id, panes: panes.iter().map(|p| PaneId::from((*p).to_owned())).collect(), active: 0 })
}

fn sample() -> DockTree {
    let root = DockNode::Split(Split {
        axis: Axis::Row,
        children: vec![area(0, &["Camera"]), area(1, &["XY"]), area(2, &["Entities", "Textures"])],
        shares: vec![0.4, 0.3, 0.3],
    });
    DockTree::from_parts(Some(root), Vec::new())
}

fn open(cx: &mut TestAppContext, locked: bool) -> (AnyWindowHandle, Entity<Host>, Rc<RefCell<Vec<DockEvent>>>) {
    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    let host = Rc::new(RefCell::new(None));
    let keep = host.clone();
    let window = cx.update(|cx| {
        let bounds = gpui_kit::Bounds { origin: gpui_kit::Point::default(), size: size(px(1300.), px(500.)) };
        let (window, _) = gpui_kit::open_window(
            gpui_kit::WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            move |_, cx| {
                let entity = cx.new(|_| Host { tree: sample(), locked, seen: sink });
                *keep.borrow_mut() = Some(entity.clone());
                entity
            },
        )
        .expect("open test window");
        window
    });
    let entity = host.borrow().clone().expect("host");
    (window, entity, seen)
}

fn panes(tree: &DockTree, area: u32) -> Option<Vec<String>> {
    tree.area(area).map(|a| a.panes.iter().map(ToString::to_string).collect())
}

#[gpui_kit::test]
fn the_dock_draws_its_areas_in_their_shares(cx: &mut TestAppContext) {
    let (window, _, _) = open(cx, false);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let widths: Vec<f32> = (0..3).map(|i| window.find(format!("dock-panel-{i}")).bounds().size.width.into()).collect();
        // 900 px less two 8 px seams, shared 40/30/30.
        let room = 900. - 16.;
        for (got, share) in widths.iter().zip([0.4, 0.3, 0.3]) {
            assert!((got - room * share).abs() < 1.5, "{widths:?}");
        }
        assert_eq!(window.within("dock-area-2").find(("tab", 1usize)).label(), Some("Textures"));
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_tab_dropped_in_another_areas_middle_joins_its_tabs(cx: &mut TestAppContext) {
    let (window, host, seen) = open(cx, false);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.within("dock-area-2").find(("tab", 1usize)).bounds().center();
        let to = window.find("dock-panel-0").bounds().center();
        window.drag(from, to, cx);
        window.render_frame(cx);
        let tree = &host.read(cx).tree;
        assert_eq!(panes(tree, 0), Some(vec!["Camera".into(), "Textures".into()]), "{:?}", seen.borrow());
        assert_eq!(panes(tree, 2), Some(vec!["Entities".into()]));
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_tab_dropped_on_another_tab_goes_before_it(cx: &mut TestAppContext) {
    let (window, host, seen) = open(cx, false);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.within("dock-area-0").find(("tab", 0usize)).bounds().center();
        let to = window.within("dock-area-2").find(("tab", 0usize)).bounds().center();
        window.drag(from, to, cx);
        window.render_frame(cx);
        let tree = &host.read(cx).tree;
        assert_eq!(panes(tree, 2), Some(vec!["Camera".into(), "Entities".into(), "Textures".into()]), "{:?}", seen.borrow());
        assert!(tree.area(0).is_none(), "the emptied area is gone");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_tab_dropped_on_an_areas_side_splits_it(cx: &mut TestAppContext) {
    let (window, host, seen) = open(cx, false);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.within("dock-area-2").find(("tab", 1usize)).bounds().center();
        let panel = window.find("dock-panel-1").bounds();
        // The bottom quarter of the middle area, away from the dock's own edge.
        let to = point(panel.center().x, panel.bottom() - px(20.));
        window.drag(from, to, cx);
        window.render_frame(cx);
        let tree = &host.read(cx).tree;
        let Some(DockNode::Split(root)) = tree.root() else { panic!("a split: {:?}", seen.borrow()) };
        let DockNode::Split(column) = &root.children[1] else { panic!("XY over Textures: {root:?}") };
        assert_eq!(column.axis, Axis::Column);
        assert!(matches!(&column.children[1], DockNode::Area(a) if a.panes == vec![PaneId::from("Textures")]));
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_tab_dropped_on_the_docks_edge_docks_to_the_window_edge(cx: &mut TestAppContext) {
    let (window, host, _) = open(cx, false);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.within("dock-area-2").find(("tab", 1usize)).bounds().center();
        window.drag(from, point(px(4.), px(200.)), cx);
        window.render_frame(cx);
        let tree = &host.read(cx).tree;
        let Some(DockNode::Split(root)) = tree.root() else { panic!("a split") };
        assert!(matches!(&root.children[0], DockNode::Area(a) if a.panes == vec![PaneId::from("Textures")]), "{root:?}");
        assert!((root.shares[0] - 0.2).abs() < 1e-4);
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_tab_let_go_outside_the_dock_floats_there(cx: &mut TestAppContext) {
    let (window, host, seen) = open(cx, false);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.within("dock-area-2").find(("tab", 1usize)).bounds().center();
        window.drag(from, point(px(1050.), px(300.)), cx);
        window.render_frame(cx);
        let tree = &host.read(cx).tree;
        assert_eq!(tree.floating().len(), 1, "{:?}", seen.borrow());
        assert_eq!(tree.floating()[0].origin, (1050., 300.));
        assert_eq!(tree.floating()[0].area.panes, vec![PaneId::from("Textures")]);
    })
    .expect("window");
}

#[gpui_kit::test]
fn dragging_a_splitter_moves_share_between_its_neighbours(cx: &mut TestAppContext) {
    let (window, host, _) = open(cx, false);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let seam = window.find("dock-split--seam-0").bounds().center();
        window.drag(seam, point(seam.x + px(60.), seam.y), cx);
        window.render_frame(cx);
        let shares = host.read(cx).tree.shares(&[]).expect("root shares").to_vec();
        let room = 900. - 16.;
        assert!((shares[0] - (0.4 + 60. / room)).abs() < 0.01, "{shares:?}");
        assert!((shares[1] - (0.3 - 60. / room)).abs() < 0.01, "{shares:?}");
        assert!((shares[2] - 0.3).abs() < 1e-4, "{shares:?}");
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_locked_dock_does_not_drag_tabs(cx: &mut TestAppContext) {
    let (window, host, seen) = open(cx, true);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.within("dock-area-2").find(("tab", 1usize)).bounds().center();
        window.drag(from, window.find("dock-panel-0").bounds().center(), cx);
        window.render_frame(cx);
        assert_eq!(host.read(cx).tree.area_of("Textures"), Some(2));
        assert!(seen.borrow().iter().all(|e| !matches!(e, DockEvent::Move { .. })), "{:?}", seen.borrow());
    })
    .expect("window");
}
