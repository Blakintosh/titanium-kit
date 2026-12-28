//! The window's modal layer: a stack of dialogs drawn over the app, owned by Titanium. It replaces Kit's `WindowState`
//! dialog stack and its styled `Dialog`; focus, Escape, backdrop dismissal and callback order are base's `Dialog`, so
//! what is here is the stack, the placement, the surface, the entrance and when Enter means the default action.
//!
//! A dialog is a closure that builds its [`DialogBuilder`] each time the layer draws, so busy, error and validation
//! states stay live (see `dialog::open`).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{Dialog as BaseDialog, DialogTitle, Positioner, RootPlugin, Scrollbar, ScrollbarAxis, TextSelection, TextSelectionScopeId};
use gpui_kit::base::actions::Confirm;
use gpui_kit::base::{ElementExt as _, Root, TestSupportExt as _};
use gpui_kit::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Context, Div, Element, ElementId, Entity, FocusHandle, GlobalElementId, InspectorElementId,
    InteractiveElement, IntoElement, KeyBinding, LayoutId, NoAction, ParentElement, Pixels, Render, ScrollHandle, StatefulInteractiveElement as _, Styled, WeakFocusHandle, Window, WindowControlArea, anchored, div,
    point, px, Animation, AnimationExt as _, BoxShadow,
};

use crate::elevation::{self, Elevation};
use crate::theme::Theme;
use crate::tokens::{Space, motion};

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) -> bool>;
type Closed = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What a dialog shows on one draw.
pub(crate) struct DialogBuilder {
    width: Pixels,
    title: Option<AnyElement>,
    children: Vec<AnyElement>,
    footer: Option<AnyElement>,
    on_ok: Handler,
    on_cancel: Handler,
    on_close: Closed,
}

impl DialogBuilder {
    fn new() -> Self {
        DialogBuilder {
            width: px(448.),
            title: None,
            children: Vec::new(),
            footer: None,
            on_ok: Rc::new(|_, _, _| true),
            on_cancel: Rc::new(|_, _, _| true),
            on_close: Rc::new(|_, _, _| {}),
        }
    }

    pub(crate) fn w(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    pub(crate) fn title(mut self, title: impl IntoElement) -> Self {
        self.title = Some(title.into_any_element());
        self
    }

    pub(crate) fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub(crate) fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    /// Enter: returns whether the dialog closes.
    pub(crate) fn on_ok(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_ok = Rc::new(handler);
        self
    }

    /// Escape or a press outside: returns whether the dialog closes.
    pub(crate) fn on_cancel(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_cancel = Rc::new(handler);
        self
    }

    /// Runs after the dialog has closed.
    pub(crate) fn on_close(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Rc::new(handler);
        self
    }
}

#[derive(Clone)]
struct Active {
    focus: FocusHandle,
    /// What had focus before the dialog opened; it gets it back when the dialog closes.
    previous: Option<WeakFocusHandle>,
    scope: TextSelectionScopeId,
    /// Where the body is scrolled to, when it is taller than the window leaves room for.
    scroll: ScrollHandle,
    build: Rc<dyn Fn(DialogBuilder, &mut Window, &mut App) -> DialogBuilder>,
}

/// The stack, kept per window as a Root plugin.
pub(crate) struct DialogLayer {
    stack: Vec<Active>,
    /// Focus to restore when the last dialog has finished closing, so a dialog opened straight after another keeps
    /// the original chain.
    pending_restore: Option<WeakFocusHandle>,
}

impl RootPlugin for DialogLayer {
    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scope = self.stack.last().map(|d| d.scope).unwrap_or_default();
        TextSelection::activate_scope(scope, window, cx);
    }
}

pub(crate) fn init(cx: &mut App) {
    // Base binds Enter to the dialog's default action, and a binding runs before any control sees the key: Enter on
    // Cancel would run the primary. The dialog takes the key in `surface` instead, once nothing inside it has.
    cx.bind_keys([KeyBinding::new("enter", NoAction, Some("Dialog"))]);
    Root::register_plugin::<DialogLayer>(cx, |_, _| DialogLayer { stack: Vec::new(), pending_restore: None });
}

fn layer(window: &Window, cx: &App) -> Option<Entity<DialogLayer>> {
    window.root::<Root>()??.read(cx).plugin::<DialogLayer>()
}

/// Opens a dialog over the window. `build` runs on every draw.
pub(crate) fn open(window: &mut Window, cx: &mut App, build: impl Fn(DialogBuilder, &mut Window, &mut App) -> DialogBuilder + 'static) {
    let Some(layer) = layer(window, cx) else { return };
    layer.update(cx, |layer, cx| {
        let mut previous = window.focused(cx).map(|h| h.downgrade());
        if let Some(pending) = layer.pending_restore.take() {
            previous = Some(pending);
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        layer.stack.push(Active { focus, previous, scope: TextSelectionScopeId::new(), scroll: ScrollHandle::new(), build: Rc::new(build) });
        // A modal confines selection to itself: drop any background selection so it can't linger or be copied.
        TextSelection::clear(window, cx);
        cx.notify();
    });
}

pub(crate) fn is_open(window: &mut Window, cx: &mut App) -> bool {
    layer(window, cx).is_some_and(|l| !l.read(cx).stack.is_empty())
}

/// Gives focus to the dialog on top itself, after the control in it that had focus went away. False with no dialog up.
pub(crate) fn focus_top(window: &mut Window, cx: &mut App) -> bool {
    let top = layer(window, cx).and_then(|layer| layer.read(cx).stack.last().map(|d| d.focus.clone()));
    top.inspect(|focus| focus.focus(window, cx)).is_some()
}

/// One dialog on the stack: the one an open put there, for as long as it stays. It is the identity of the focus handle
/// the open made for that entry (GPUI's focus ids are versioned, so one is never handed out twice), so it equals only
/// itself, and a dialog opened later (the same one again included) is another. Holding one keeps nothing alive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogId(WeakFocusHandle);

/// The dialog at the top of the stack, the one [`close`] closes; `None` with no dialog up. Read from the stack, never
/// from where focus is.
pub(crate) fn top(window: &Window, cx: &App) -> Option<DialogId> {
    let layer = layer(window, cx)?;
    layer.read(cx).stack.last().map(|d| DialogId(d.focus.downgrade()))
}

/// Closes the top dialog and gives focus back to what had it.
pub(crate) fn close(window: &mut Window, cx: &mut App) {
    let Some(layer) = layer(window, cx) else { return };
    layer.update(cx, |layer, cx| {
        let handle = layer.stack.pop().and_then(|d| d.previous).and_then(|h| h.upgrade());
        if let Some(handle) = handle {
            window.focus(&handle, cx);
        }
        TextSelection::clear(window, cx);
        cx.notify();
    });
}

/// Closes the top dialog but hands focus back only after the exit time, unless another dialog opened meanwhile.
fn close_later(window: &mut Window, cx: &mut App) {
    let Some(layer) = layer(window, cx) else { return };
    layer.update(cx, |layer, cx| {
        if let Some(handle) = layer.stack.pop().and_then(|d| d.previous).and_then(|h| h.upgrade()) {
            let remaining = layer.stack.len();
            layer.pending_restore = Some(handle.downgrade());
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.stack.len() == remaining {
                        window.focus(&handle, cx);
                    }
                    this.pending_restore = None;
                });
            })
            .detach();
        }
        TextSelection::clear(window, cx);
        cx.notify();
    });
}

impl Render for DialogLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stack.is_empty() {
            return div().into_any_element();
        }
        let count = self.stack.len();
        let dialogs: Vec<AnyElement> = self
            .stack
            .clone()
            .into_iter()
            .enumerate()
            .map(|(ix, active)| {
                let spec = (active.build)(DialogBuilder::new(), window, cx);
                // Only the top dialog dims what is behind it.
                surface(spec, active, ix, ix + 1 == count, window, cx)
            })
            .collect();
        div().absolute().inset_0().debug_selector(|| "dialog-layer".to_string()).children(dialogs).into_any_element()
    }
}

/// How far the sheet's content sits in from its rim: the padding is split so the clip (`inner`) starts a whole
/// corner radius in from the top and bottom edges. GPUI clips to rectangles, not to the radius, so anything a child
/// paints (a full-bleed list, a row's highlight) is cut off before it can reach the rounded corners.
const CORNER_CLEAR: f32 = 8.;
/// The rest of the vertical padding, inside the clip, so a button's contact shadow at the bottom isn't cut off.
const INNER_Y: f32 = 12.;
/// The sheet's side padding: title, body and footer share one left edge.
const PAD_X: f32 = 20.;

/// The sheet a dialog draws on, at rest: the overlay surface with the modal rim and radius, the title, the body and
/// the footer, everything inside kept clear of the corners. The shadow and the entrance are the caller's.
///
/// A body taller than the window scrolls between the title and the footer, which stay put, and a control Tab reaches
/// is brought into view.
fn sheet(
    title: Option<AnyElement>,
    children: Vec<AnyElement>,
    footer: Option<AnyElement>,
    scroll: &ScrollHandle,
    width: Pixels,
    max_height: Pixels,
    cx: &App,
) -> Div {
    let p = Theme::get(cx).palette;
    let pad_x = px(PAD_X);
    let mut body = div().flex().flex_col().gap(Space::S4.px()).flex_1().min_h_0().overflow_hidden();
    if let Some(title) = title {
        body = body.child(DialogTitle::new().pl(pad_x).pr(pad_x).child(title));
    }
    if !children.is_empty() {
        let content = div()
            .id("dialog-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(scroll)
            // `flex_none`: the content keeps its own height, so what doesn't fit scrolls instead of being squeezed.
            .child(div().flex().flex_col().flex_none().pl(pad_x).pr(pad_x).children(children));
        let viewport = div().relative().flex().flex_col().flex_1().min_h_0().overflow_hidden();
        body = body.child(
            Scrollbar::bind_scroll_parent(viewport, Rc::new(scroll.clone()), ScrollbarAxis::Vertical).child(content).child(Scrollbar::vertical(scroll)),
        );
    }
    let mut inner = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(Space::S5.px())
        .pt(px(INNER_Y))
        .pb(px(INNER_Y))
        .overflow_hidden()
        .child(body);
    if let Some(footer) = footer {
        inner = inner.child(div().flex_none().pl(pad_x).pr(pad_x).child(footer));
    }
    let radius = Elevation::Modal.radius().px();
    div()
        .flex()
        .flex_col()
        .bg(p.overlay.hsla())
        .text_color(p.fg.hsla())
        .border_1()
        .border_color(elevation::rim(cx))
        .rounded(radius)
        .min_h(px(96.))
        .py(px(CORNER_CLEAR))
        .w(width)
        .max_h(max_height)
        .child(inner)
}

/// A dialog's sheet drawn in place, at rest and lifted, outside the layer: for the gallery, which shows the surface
/// without opening a dialog.
pub(crate) fn preview(build: impl FnOnce(DialogBuilder) -> DialogBuilder, cx: &App) -> AnyElement {
    let spec = build(DialogBuilder::new());
    sheet(spec.title, spec.children, spec.footer, &ScrollHandle::new(), spec.width, px(10_000.), cx)
        .shadow(elevation::shadows(Elevation::Modal, cx))
        .into_any_element()
}

/// The modal shadow at `delta` of its strength, from the stack at full strength (the animation's closure has no
/// `App` to ask `elevation::shadows_at` with; scaling every layer's alpha is the same thing).
fn faded(stack: &[BoxShadow], delta: f32) -> Vec<BoxShadow> {
    let k = delta.clamp(0., 1.);
    stack.iter().map(|s| BoxShadow { color: s.color.opacity(k), ..s.clone() }).collect()
}

fn surface(spec: DialogBuilder, active: Active, ix: usize, top: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let view = window.viewport_size();
    let margin = px(16.);
    let offset = px(ix as f32 * 16.);
    let y = view.height / 10. + offset;
    let width = spec.width.min((view.width - margin * 2.).max(px(0.)));
    let x = (view.width - width) / 2.;
    let max_height = (view.height - margin * 2. - offset).max(px(0.));
    let animated = !cx.reduce_motion();
    let animation = Animation::new(motion::OPEN).with_easing(motion::open_easing());
    let travel = px(4.);
    let (on_ok, on_cancel, on_close) = (spec.on_ok, spec.on_cancel, spec.on_close);
    let stack = elevation::shadows(Elevation::Modal, cx);

    let panel = sheet(spec.title, spec.children, spec.footer, &active.scroll, width, max_height, cx)
        .id(ix)
        .test_support()
        .debug_selector(move || format!("dialog-{ix}"))
        .occlude();
    let panel = if animated {
        panel
            .with_animation("slide-down-shadow", animation.clone(), move |surface, delta| surface.shadow(faded(&stack, delta)))
            .text_selection_scope(active.scope)
            .into_any_element()
    } else {
        panel.shadow(stack).text_selection_scope(active.scope).into_any_element()
    };
    let panel = if animated {
        Entrance::new(panel, travel, margin)
            .with_animation("dialog-settle", animation.clone(), |mut surface, delta| {
                surface.progress = delta;
                surface
            })
            .into_any_element()
    } else {
        panel
    };

    let base = BaseDialog::new(cx)
        .layer(ix, top)
        .focus_handle(active.focus.clone())
        .close_on_escape(true)
        .close_on_backdrop_press(true)
        .dismiss_below_y(px(34.))
        .backdrop(div().absolute().size_full().window_control_area(WindowControlArea::Drag).when_dim(top, elevation::scrim(cx)))
        .on_ok(move |event, window, cx| on_ok(event, window, cx))
        .on_cancel(move |event, window, cx| on_cancel(event, window, cx))
        .on_close(move |event, window, cx| on_close(event, window, cx))
        .request_close(move |deferred, window, cx| if deferred { close_later(window, cx) } else { close(window, cx) })
        .popup(Positioner::corner(Anchor::TopLeft, point(x, y)).margin(margin).child(panel));

    let layer = div().id("dialog").test_support().occlude().w(view.width).h(view.height).child(base);
    // The focused button, list or menu stops the Enter it acts on; what is left (a text field's) is the default action.
    let layer = layer.on_key_down(|event, window, cx| {
        if crate::focus::is_press(event, &["enter"]) {
            cx.stop_propagation();
            window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
        }
    });
    let layer = if animated {
        layer.with_animation("fade-in", animation, |layer, delta| layer.opacity(delta)).into_any_element()
    } else {
        layer.into_any_element()
    };
    anchored().position(point(px(0.), px(0.))).snap_to_window().child(layer).into_any_element()
}

trait Dim: Sized {
    fn when_dim(self, on: bool, color: gpui_kit::Hsla) -> Self;
}

impl<T: Styled> Dim for T {
    fn when_dim(self, on: bool, color: gpui_kit::Hsla) -> Self {
        if on { self.bg(color) } else { self }
    }
}

/// Applies the entrance's travel after the positioner has resolved the resting bounds, so paint, hit testing and
/// accessibility follow the same offset.
struct Entrance {
    child: AnyElement,
    travel: Pixels,
    top_limit: Pixels,
    progress: f32,
}

impl Entrance {
    fn new(child: AnyElement, travel: Pixels, top_limit: Pixels) -> Self {
        Entrance { child, travel, top_limit, progress: 0. }
    }
}

impl Element for Entrance {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let available = (bounds.top() - self.top_limit).max(px(0.));
        let travel = self.travel.max(px(0.)).min(available);
        let offset = point(px(0.), -travel * (1. - self.progress.clamp(0., 1.)));
        window.with_element_offset(offset, |window| self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }
}
