//! A drag handle between two side-by-side panes, and the fixed-width pane it resizes. The app keeps the width (and
//! saves it); the handle only reports where the pointer took it.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, DragMoveEvent, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, Pixels, Render, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div,
    px,
};

use crate::focus::FocusRing as _;
use crate::icon::Icon;
use crate::theme::Theme;
use crate::tokens::Radius;

/// How far either side of its line the handle can be caught (the strip is twice this wide).
const REACH: f32 = 5.;

/// Which pane the handle sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The pane left of the handle (an Explorer): dragging right widens it.
    Leading,
    /// The pane right of the handle (an Inspector): dragging left widens it.
    Trailing,
}

/// A pane of a width the app worked out (one the user sized): it keeps that width whatever its content wants.
///
/// # Use when
/// A side pane the user can resize with a [`Splitter`].
/// # Example
/// ```ignore
/// SizedPane::new(width).child(explorer).handle(Splitter::new("explorer-split", Edge::Leading, width, 200., 480.), Edge::Leading)
/// ```
#[derive(IntoElement)]
pub struct SizedPane {
    width: f32,
    children: Vec<AnyElement>,
    handle: Option<(AnyElement, Edge)>,
}

impl SizedPane {
    pub fn new(width: f32) -> Self {
        SizedPane { width, children: Vec::new(), handle: None }
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl SizedPane {
    /// The [`Splitter`] that sizes this pane, laid over its `edge` (the right edge for [`Edge::Leading`]) so it takes
    /// no room of its own.
    pub fn handle(mut self, handle: impl IntoElement, edge: Edge) -> Self {
        self.handle = Some((handle.into_any_element(), edge));
        self
    }
}

impl RenderOnce for SizedPane {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let pane = div().relative().flex().flex_col().flex_none().min_h_0().w(px(self.width)).children(self.children);
        match self.handle {
            None => pane,
            Some((handle, edge)) => {
                let over = div().absolute().top_0().bottom_0().child(handle);
                pane.child(match edge {
                    Edge::Leading => over.right(px(-REACH)),
                    Edge::Trailing => over.left(px(-REACH)),
                })
            }
        }
    }
}

type Resize = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type Reset = Rc<dyn Fn(&mut Window, &mut App)>;

/// A drag handle: its line lights in the accent colour while the strip is hovered, and stays lit for the whole drag
/// wherever the pointer goes (AP-WIN-10). Double-click resets to the default width.
///
/// # Use when
/// Two panes side by side where the user decides how much room each gets.
/// # Don't use when
/// The panes are stacked: use `VerticalSplit`.
#[derive(IntoElement)]
pub struct Splitter {
    id: ElementId,
    edge: Edge,
    width: f32,
    min: f32,
    max: f32,
    on_resize: Option<Resize>,
    on_reset: Option<Reset>,
    hairline: bool,
    label: Option<SharedString>,
}

impl Splitter {
    /// `width` is the sized pane's width now; the handle reports widths between `min` and `max`.
    pub fn new(id: impl Into<ElementId>, edge: Edge, width: f32, min: f32, max: f32) -> Self {
        Splitter { id: id.into(), edge, width, min, max, on_resize: None, on_reset: None, hairline: false, label: None }
    }
    /// Called with the new width as the pointer moves.
    pub fn on_resize(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_resize = Some(Rc::new(handler));
        self
    }
    /// The 10 px strip carries a line at rest (the hairline between two panes of one card); it thickens to 3 px in the
    /// accent colour under the pointer and while dragged.
    pub fn hairline(mut self) -> Self {
        self.hairline = true;
        self
    }
    /// The accessible name (default "Resize the panes").
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Called on a double-click: the app puts the pane back to its default width.
    pub fn on_reset(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(handler));
        self
    }
}

/// A drag that started on a handle: the handle's key. GPUI hands a drag's moves to every listener for its type, so
/// each handle answers only its own.
#[derive(Clone)]
struct HandleDrag(SharedString);

/// Dragging shows nothing under the pointer; the panes move instead.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        div()
    }
}

impl RenderOnce for Splitter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let key = SharedString::from(format!("{:?}", self.id));
        // Where the pointer and the width were when the handle was pressed: GPUI starts the drag a few pixels
        // later, so the width follows the pointer's travel from the press.
        let pressed: Entity<(Pixels, f32)> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{key}-pressed"))), cx, |_, _| (px(0.), 0.));
        let (width, edge, min, max) = (self.width, self.edge, self.min, self.max);
        let down = pressed.clone();
        let resize = self.on_resize.clone();
        let reset = self.on_reset.clone();
        let accent = p.accent.hsla();
        let (hairline, rest) = (self.hairline, p.border.hsla());
        let mut handle = div()
            .id(self.id)
            .group(key.clone())
            .test_support()
            .role(Role::Splitter)
            .aria_label(self.label.unwrap_or_else(|| SharedString::from("Resize the panes")))
            .aria_value(format!("{width:.0} px"))
            .flex_none()
            .h_full()
            .w(px(REACH * 2.))
            .relative()
            .occlude()
            .cursor_col_resize()
            .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                down.update(cx, |d, _| *d = (e.position.x, width));
                if e.click_count == 2
                    && let Some(reset) = &reset
                {
                    reset(window, cx);
                }
            })
            .on_drag(HandleDrag(key.clone()), |_, _, _, cx| cx.new(|_| NoPreview))
            .child(
                div()
                    .id("line")
                    .bg(if hairline { rest } else { gpui_kit::transparent_black() })
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(REACH - 0.5))
                    .w(px(1.))
                    // The whole strip lights the line; a press keeps it lit until the release, however far the
                    // pointer strays from the strip while it drags.
                    .group_hover(key.clone(), move |s| if hairline { s.bg(accent).left(px(REACH - 1.5)).w(px(3.)) } else { s.bg(accent) })
                    .group_active(key.clone(), move |s| if hairline { s.bg(accent).left(px(REACH - 1.5)).w(px(3.)) } else { s.bg(accent) }),
            );
        if let Some(resize) = resize {
            let own = key.clone();
            handle = handle.on_drag_move(move |e: &DragMoveEvent<HandleDrag>, window, cx| {
                if e.drag(cx).0 != own {
                    return;
                }
                let (pointer, start) = *pressed.read(cx);
                let travel: f32 = (e.event.position.x - pointer).into();
                let next = match edge {
                    Edge::Leading => start + travel,
                    Edge::Trailing => start - travel,
                };
                resize(next.clamp(min, max), window, cx);
            });
        }
        handle
    }
}

/// How wide a side pane is while it's folded away (Apex's collapsed Explorer).
pub const COLLAPSED_WIDTH: f32 = 44.;

/// A side pane folded to a 44 px rail: one strip, the pane's height, that brings it back. It is a button (a tab stop
/// with the focus ring; Enter, Space or a click unfold the pane) named by `label`, which is also its tooltip.
///
/// # Use when
/// A side pane the user hid (Show Explorer off) should stay one click away, where it was.
/// # Don't use when
/// The pane is gone for a layout that doesn't want it at all (a maximized preview): draw nothing.
/// # Example
/// ```ignore
/// CollapsedPane::new("explorer-strip", "Show Explorer", "Show Explorer (Ctrl+B)").on_expand(|window, cx| show(window, cx))
/// ```
#[derive(IntoElement)]
pub struct CollapsedPane {
    id: ElementId,
    label: SharedString,
    tooltip: SharedString,
    on_expand: Option<Reset>,
}

impl CollapsedPane {
    /// `label` names the strip ("Show Explorer"); `tooltip` says it with its key ("Show Explorer (Ctrl+B)").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, tooltip: impl Into<SharedString>) -> Self {
        CollapsedPane { id: id.into(), label: label.into(), tooltip: tooltip.into(), on_expand: None }
    }
    /// Called on a click, Enter or Space: the app shows the pane again.
    pub fn on_expand(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_expand = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CollapsedPane {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let focus = crate::focus::handle(&self.id, true, window, cx);
        let (hover, muted, fg) = (p.hover.hsla(), p.muted.hsla(), p.fg.hsla());
        let tip = self.tooltip;
        let (click, keys) = (self.on_expand.clone(), self.on_expand);
        div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label)
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
            .flex_none()
            .h_full()
            .w(px(COLLAPSED_WIDTH))
            .flex()
            .flex_col()
            .items_center()
            .pt(px(10.))
            // Docked: square, as the panes it stands in for.
            .rounded(Radius::Xl.px())
            .text_color(muted)
            .cursor_pointer()
            .hover(move |s| s.bg(hover).text_color(fg))
            .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
            .on_click(move |_, window, cx| {
                if let Some(expand) = &click {
                    expand(window, cx);
                }
            })
            .on_key_down(move |event, window, cx| {
                if crate::focus::is_press(event, &["enter", "space"])
                    && let Some(expand) = &keys
                {
                    cx.stop_propagation();
                    expand(window, cx);
                }
            })
            .child(Icon::PanelOpen.small())
    }
}
