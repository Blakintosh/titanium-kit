//! L1 primitives: the only layout app code has. They take tokens, never lengths or colours, and they
//! don't expose GPUI's `Styled` surface.

use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled,
    TestSupportExt, Window, div,
};

use crate::theme::{Border, Fg, Surface, Theme};
use crate::tokens::{Radius, Space, Text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
}

/// A flex row or column. Create with [`vstack`] or [`hstack`].
///
/// # Use when
/// Arranging children with a token gap and padding.
/// # Don't use when
/// You need a coloured or bordered region: use [`panel`].
/// # Example
/// ```ignore
/// vstack().gap(Space::S2).pad(Space::S4).child(text(Text::Body, "Hello"))
/// ```
#[derive(IntoElement)]
pub struct Stack {
    vertical: bool,
    gap: Space,
    pad_x: Space,
    pad_y: Space,
    align: Option<Align>,
    justify: Option<Justify>,
    grow: bool,
    fill: bool,
    surface: Option<Surface>,
    border: Option<Border>,
    radius: Option<Radius>,
    width: Option<crate::tokens::Width>,
    id: Option<ElementId>,
    scroll: bool,
    scrollbar: bool,
    wrap: bool,
    max_height: Option<f32>,
    min_height: Option<f32>,
    height: Option<f32>,
    focus: Option<gpui_kit::FocusHandle>,
    accent_edge: bool,
    children: Vec<AnyElement>,
}

/// How far outside a stack's left edge its accent edge is drawn, and how thick it is.
const EDGE_OUTSET: f32 = 6.;
const EDGE_WIDTH: f32 = 2.;
/// How far the accent edge stops short of the stack's top and bottom.
const EDGE_INSET: f32 = 4.;
/// A pane header's height in px: 35 px plus its 1 px hairline under it matches a 36 px `TopRow` tab strip to the pixel.
const PANE_HEADER_HEIGHT: f32 = 35.;

pub fn vstack() -> Stack {
    Stack::new(true)
}

pub fn hstack() -> Stack {
    Stack::new(false)
}

/// A pane's header strip ("Preview", "Assets", "Filters"): 35 px tall (36 px with its 1 px hairline under it,
/// matching a 36 px `TopRow` tab bar to the pixel), 12 px side padding, items centred vertically.
pub fn pane_header() -> Stack {
    let mut stack = Stack::new(false);
    stack.pad_x = Space::S3;
    stack.gap = Space::S1;
    stack.align = Some(Align::Center);
    stack.height = Some(PANE_HEADER_HEIGHT);
    stack
}

/// A stack with a surface behind it: cards, wells, bars.
pub fn panel(surface: Surface) -> Stack {
    let mut stack = Stack::new(true);
    stack.surface = Some(surface);
    stack
}

impl Stack {
    fn new(vertical: bool) -> Self {
        Stack {
            vertical,
            gap: Space::S0,
            pad_x: Space::S0,
            pad_y: Space::S0,
            align: None,
            justify: None,
            grow: false,
            fill: false,
            surface: None,
            border: None,
            radius: None,
            width: None,
            id: None,
            scroll: false,
            scrollbar: false,
            wrap: false,
            max_height: None,
            min_height: None,
            height: None,
            focus: None,
            accent_edge: false,
            children: Vec::new(),
        }
    }

    pub fn gap(mut self, gap: Space) -> Self {
        self.gap = gap;
        self
    }
    pub fn pad(mut self, pad: Space) -> Self {
        self.pad_x = pad;
        self.pad_y = pad;
        self
    }
    pub fn pad_x(mut self, pad: Space) -> Self {
        self.pad_x = pad;
        self
    }
    pub fn pad_y(mut self, pad: Space) -> Self {
        self.pad_y = pad;
        self
    }
    pub fn align(mut self, align: Align) -> Self {
        self.align = Some(align);
        self
    }
    pub fn justify(mut self, justify: Justify) -> Self {
        self.justify = Some(justify);
        self
    }
    /// Take the remaining space along the parent's axis.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }
    /// Fill the parent in both directions.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
    pub fn border(mut self, border: Border) -> Self {
        self.border = Some(border);
        self
    }
    pub fn radius(mut self, radius: Radius) -> Self {
        self.radius = Some(radius);
        self
    }
    /// A fixed width from the `Width` scale (a value column, an icon slot); it doesn't shrink.
    pub fn width(mut self, width: crate::tokens::Width) -> Self {
        self.width = Some(width);
        self
    }
    /// Give the stack an id so Chase can find it (`#id`).
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
    /// Tracks a focus handle, so the stack and what's inside it count as focused (a list that keeps a search box's
    /// suggestions open while it's clicked).
    pub fn track_focus(mut self, focus: &gpui_kit::FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }
    /// A row that runs on to the next line when its children don't fit (pills, chips).
    pub fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }
    /// Scrolls vertically when the children don't fit (a side column of details). The id names it for Chase.
    pub fn scroll(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self.scroll = true;
        self
    }
    /// With [`Stack::scroll`]: a bar at the right edge while there is more than fits, so what is out of sight is known
    /// to be there. The stack takes the room left in its column.
    pub fn scrollbar(mut self) -> Self {
        self.scrollbar = true;
        self
    }
    /// The most the stack grows before it scrolls (with [`Stack::scroll`]): the long middle of a dialog.
    pub fn max_height(mut self, height: crate::list::ListHeight) -> Self {
        self.max_height = height.px_or_none();
        self
    }
    /// At least as tall as a control of `size`: a bar whose fields come and go (a bulk bar's hint, then its editor)
    /// keeps its height, so nothing under it moves.
    pub fn min_height(mut self, size: crate::tokens::ControlSize) -> Self {
        self.min_height = Some(f32::from(size.height()));
        self
    }
    /// While `on`, a 2 px accent bar just outside the stack's left edge (6 px out, in the padding of what holds it):
    /// the row of a list that is in force, such as a filter that is on among ones that are off. Nothing inside moves
    /// when it comes and goes. Give the parent at least 8 px of left padding.
    pub fn accent_edge(mut self, on: bool) -> Self {
        self.accent_edge = on;
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }

    fn styled(self, cx: &App) -> (Div, Option<ElementId>, Vec<AnyElement>) {
        let palette = &Theme::get(cx).palette;
        let mut d = div().flex().gap(self.gap.px()).px(self.pad_x.px()).py(self.pad_y.px());
        d = if self.vertical { d.flex_col() } else { d.flex_row() };
        d = match self.align {
            Some(Align::Start) => d.items_start(),
            Some(Align::Center) => d.items_center(),
            Some(Align::End) => d.items_end(),
            Some(Align::Stretch) | None => d,
        };
        d = match self.justify {
            Some(Justify::Start) | None => d,
            Some(Justify::Center) => d.justify_center(),
            Some(Justify::End) => d.justify_end(),
            Some(Justify::Between) => d.justify_between(),
        };
        if self.wrap {
            d = d.flex_wrap();
        }
        if self.grow {
            d = d.flex_1().min_w_0().min_h_0();
        }
        if self.fill {
            d = d.size_full();
        }
        if let Some(surface) = self.surface {
            d = d.bg(Theme::hsla(Theme::get(cx).surface_color(surface)));
        }
        if let Some(border) = self.border {
            d = d.border_1().border_color(Theme::hsla(palette.border(border)));
        }
        if let Some(width) = self.width {
            d = d.flex_none().w(gpui_kit::px(width.px()));
        }
        if let Some(radius) = self.radius {
            d = d.rounded(radius.px());
        }
        if let Some(h) = self.max_height {
            d = d.max_h(gpui_kit::px(h));
        }
        if let Some(h) = self.min_height {
            // The control's height inside the stack's own padding.
            d = d.min_h(gpui_kit::px(h) + self.pad_y.px() * 2.);
        }
        if let Some(h) = self.height {
            d = d.flex_none().h(gpui_kit::px(h));
        }
        if let (Some(focus), None) = (&self.focus, &self.id) {
            d = d.track_focus(focus);
        }
        (d, self.id, self.children)
    }
}

impl RenderOnce for Stack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::base::{Scrollbar, ScrollbarAxis};
        let scroll = self.scroll;
        let scrollbar = self.scrollbar;
        let focus = self.focus.clone();
        let edge = self.accent_edge.then(|| {
            div()
                .absolute()
                .left(gpui_kit::px(-EDGE_OUTSET))
                .top(gpui_kit::px(EDGE_INSET))
                .bottom(gpui_kit::px(EDGE_INSET))
                .w(gpui_kit::px(EDGE_WIDTH))
                .rounded(gpui_kit::px(1.))
                .bg(Theme::get(cx).palette.accent.hsla())
        });
        let (d, id, children) = self.styled(cx);
        let d = match edge {
            Some(edge) => d.relative().child(edge),
            None => d,
        };
        // A named stack is observed by Chase, and an observed element only records a focus handle given after
        // `test_support()` (a handle on the bare div leaves the probe with "focus binding was not observed").
        match id {
            Some(id) if scroll => {
                let d = d.id(id.clone()).test_support();
                let d = if let Some(f) = &focus { d.track_focus(f) } else { d };
                let handle = window.use_keyed_state((id, "scroll"), cx, |_, _| gpui_kit::ScrollHandle::new()).read(cx).clone();
                let d = Scrollbar::bind_scroll_parent(d, std::rc::Rc::new(handle.clone()), ScrollbarAxis::Vertical);
                let d = d.overflow_y_scroll().min_h_0().track_scroll(&handle).children(children);
                if !scrollbar {
                    return d.into_any_element();
                }
                let room = div().relative().flex().flex_col().flex_1().min_w_0().min_h_0();
                room.child(d.flex_1()).children(crate::list::scrollbar_over(&handle)).into_any_element()
            }
            Some(id) => {
                let d = d.id(id).test_support();
                let d = if let Some(f) = &focus { d.track_focus(f) } else { d };
                d.children(children).into_any_element()
            }
            None => d.children(children).into_any_element(),
        }
    }
}

/// Text in a token style and colour.
#[derive(IntoElement)]
pub struct Label {
    style: Text,
    fg: Fg,
    content: SharedString,
    truncate: bool,
    tooltip: Option<SharedString>,
    intent: Option<crate::theme::Intent>,
    strike: bool,
    italic: bool,
    live: Option<(&'static str, &'static str)>,
}

pub fn text(style: Text, content: impl Into<SharedString>) -> Label {
    Label { style, fg: Fg::Default, content: content.into(), truncate: false, tooltip: None, intent: None, strike: false, italic: false, live: None }
}

impl Label {
    pub fn fg(mut self, fg: Fg) -> Self {
        self.fg = fg;
        self
    }
    /// Text that carries a state: rose for a problem ("which isn't in any loaded GDT"), amber for a warning. Never
    /// for decoration.
    pub fn intent(mut self, intent: crate::theme::Intent) -> Self {
        self.intent = Some(intent);
        self
    }
    /// One line, ending in an ellipsis when it doesn't fit.
    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }
    /// Slanted: a thing that isn't yours (a shipped alias).
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    /// A line through the text: the value a choice had before it was replaced.
    pub fn strike(mut self) -> Self {
        self.strike = true;
        self
    }
    /// A tooltip: the whole text of a truncated label, or what a terse one means ("bulletweapon in zm_weapons.gdt").
    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }
    /// Text that answers what someone just did ("3 of 120 lines" after a search): a screen reader reads it out as
    /// `name` when it changes. It takes the place of a tooltip.
    pub fn live(mut self, id: &'static str, name: &'static str) -> Self {
        self.live = Some((id, name));
        self
    }
}

impl RenderOnce for Label {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = &Theme::get(cx).palette;
        let (size, line, weight, face) = self.style.metrics();
        let mut d = div()
            .text_size(size)
            .line_height(line)
            .font_weight(weight)
            .font_family(face.family())
            .text_color(match self.intent {
                Some(i) => palette.intent(i).hsla(),
                None => Theme::hsla(palette.fg(self.fg)),
            });
        if self.truncate {
            d = d.truncate();
        }
        if self.strike {
            d = d.line_through();
        }
        if self.italic {
            d = d.italic();
        }
        if let Some((id, name)) = self.live {
            let d = d.id(id).role(gpui_kit::Role::Status).aria_label(name).aria_value(self.content.clone()).test_support();
            return d.child(self.content).into_any_element();
        }
        match self.tooltip {
            Some(tip) => d
                .id(SharedString::from(format!("tip:{}", self.content)))
                .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
                .child(self.content)
                .into_any_element(),
            None => d.child(self.content).into_any_element(),
        }
    }
}

/// A 1 px hairline across a vertical stack.
#[derive(IntoElement)]
pub struct Divider;

pub fn divider() -> Divider {
    Divider
}

impl RenderOnce for Divider {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = &Theme::get(cx).palette;
        div().h(gpui_kit::px(1.)).w_full().bg(Theme::hsla(palette.border(Border::Default)))
    }
}

impl Divider {
    /// The upright form: a 1 px hairline the full height of its row (between groups in a bar).
    pub fn vertical() -> VerticalDivider {
        VerticalDivider
    }
}

/// A 1 px upright hairline the full height of the row it sits in, in the border colour. It never shrinks away when the
/// row is tight.
///
/// # Use when
/// Setting groups apart along a horizontal stack: a bar's tools, the title bar's slots.
/// # Don't use when
/// Rows in a column: use [`divider`]. Two panes meeting: their own borders are the line.
/// # Example
/// ```ignore
/// hstack().align(Align::Center).child(undo).child(divider_vertical()).child(save)
/// ```
#[derive(IntoElement)]
pub struct VerticalDivider;

/// A 1 px upright hairline across a horizontal stack.
pub fn divider_vertical() -> VerticalDivider {
    VerticalDivider
}

impl RenderOnce for VerticalDivider {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = &Theme::get(cx).palette;
        div().flex_none().w(gpui_kit::px(1.)).h_full().self_stretch().bg(Theme::hsla(palette.border(Border::Default)))
    }
}

/// The faint neutral a row or a tab takes under the pointer: a few percent of white on a dark theme, of black on a light
/// one, so it reads on any surface without becoming a block of colour. A contrast theme gets its own hover role.
pub(crate) fn whisper(cx: &App) -> gpui_kit::Hsla {
    let theme = Theme::get(cx);
    if crate::theme::forced_colors(cx) {
        theme.palette.hover.hsla()
    } else if theme.id.is_dark() {
        gpui_kit::hsla(0., 0., 1., 0.045)
    } else {
        gpui_kit::hsla(0., 0., 0., 0.04)
    }
}

/// A stronger neutral than [`whisper`]: a selection in a list that doesn't have the keyboard, and quiet pills.
pub(crate) fn neutral_wash(cx: &App) -> gpui_kit::Hsla {
    let theme = Theme::get(cx);
    if crate::theme::forced_colors(cx) {
        theme.palette.hover.hsla()
    } else if theme.id.is_dark() {
        gpui_kit::hsla(0., 0., 1., 0.08)
    } else {
        gpui_kit::hsla(0., 0., 0., 0.06)
    }
}

/// The tint under a selected row: the accent at 14%. Under a contrast theme there is no tint; the row's bar and edge say
/// it.
pub(crate) fn selection_wash(cx: &App) -> gpui_kit::Hsla {
    if crate::theme::forced_colors(cx) { gpui_kit::transparent_black() } else { Theme::get(cx).palette.accent.with_alpha(0.14).hsla() }
}

/// Pushes siblings apart in a stack.
#[derive(IntoElement)]
pub struct Spacer;

pub fn spacer() -> Spacer {
    Spacer
}

impl RenderOnce for Spacer {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().flex_1()
    }
}

/// A focusable region that receives actions (keyboard shortcuts). It lays out like a filled vertical stack and
/// exposes no styling: only a key context, a focus handle and action handlers.
#[derive(IntoElement)]
pub struct KeyScope {
    inner: Div,
}

pub fn key_scope(context: &'static str, focus: &gpui_kit::FocusHandle) -> KeyScope {
    KeyScope { inner: div().key_context(context).track_focus(focus).size_full().flex().flex_col() }
}

impl KeyScope {
    pub fn on_action<A: gpui_kit::Action>(mut self, handler: impl Fn(&A, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_action(handler);
        self
    }
    /// Handles an action before anything inside sees it (a field's own Ctrl+Z, when the view's undo comes first).
    /// The handler calls `cx.stop_propagation()` to keep it from the focused element.
    pub fn capture_action<A: gpui_kit::Action>(mut self, handler: impl Fn(&A, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.capture_action(handler);
        self
    }
    /// Keys no focused element took (the arrows over a control that doesn't use them).
    pub fn on_key_down(mut self, handler: impl Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_key_down(handler);
        self
    }
    /// The mouse's back and forward buttons anywhere inside: `forward` is false for back. Windows apps navigate on
    /// them (Apex's history, AP-WIN-18).
    pub fn on_navigate(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        use gpui_kit::{MouseButton, NavigationDirection};
        let handler = std::rc::Rc::new(handler);
        for (direction, forward) in [(NavigationDirection::Back, false), (NavigationDirection::Forward, true)] {
            let handler = handler.clone();
            self.inner = self.inner.on_mouse_down(MouseButton::Navigate(direction), move |_, window, cx| handler(forward, window, cx));
        }
        self
    }
    /// A modifier key went down or up while focus is inside (Ctrl released ends a Ctrl+Tab walk).
    pub fn on_modifiers_changed(mut self, handler: impl Fn(&gpui_kit::ModifiersChangedEvent, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_modifiers_changed(handler);
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.inner = self.inner.child(child);
        self
    }
}

impl RenderOnce for KeyScope {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.inner
    }
}

/// Content whose width is written to `width` every frame, so the app can lay out around it (a filter that folds when the
/// tabs beside it need the room). `on_change` runs, deferred, when the width moved by more than a pixel.
///
/// # Use when
/// A layout decision depends on how much room a row has or how much a sibling takes.
/// # Don't use when
/// A fixed or flexible layout can express it.
#[derive(IntoElement)]
pub struct Measured {
    width: std::rc::Rc<std::cell::Cell<f32>>,
    content: AnyElement,
    fill: bool,
    on_change: Option<Notify>,
}

/// Told, deferred, that something moved.
type Notify = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

pub fn measured(width: &std::rc::Rc<std::cell::Cell<f32>>, content: impl IntoElement) -> Measured {
    Measured { width: width.clone(), content: content.into_any_element(), fill: false, on_change: None }
}

impl Measured {
    /// Takes all the room it's given (a row), instead of shrinking to its content.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(std::rc::Rc::new(handler));
        self
    }
}

impl RenderOnce for Measured {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        use gpui_kit::base::ElementExt as _;
        let (width, on_change) = (self.width, self.on_change);
        let el = div().flex().on_prepaint(move |bounds, window, cx| {
            let now = f32::from(bounds.size.width);
            if (width.get() - now).abs() > 1. {
                width.set(now);
                if let Some(changed) = on_change.clone() {
                    window.defer(cx, move |window, cx| changed(window, cx));
                }
            }
        });
        let el = if self.fill { el.w_full() } else { el };
        el.child(self.content)
    }
}

/// A child view of a fixed width that stretches to its row's height, drawn from the last frame's layout until the view notifies: for a side
/// column (an Inspector) beside something that redraws every frame while it scrolls.
///
/// # Use when
/// A heavy, self-contained side view whose content changes rarely next to a busy one.
/// # Don't use when
/// The view's size depends on its content: a cached view is laid out from its style, never measured.
pub fn cached_view<V: gpui_kit::Render>(view: &gpui_kit::Entity<V>, width: crate::tokens::Width) -> AnyElement {
    view.clone().cached(gpui_kit::StyleRefinement::default().w(gpui_kit::px(width.px())).min_h_0().flex_none().flex().flex_col()).into_any_element()
}

/// A child view that takes the room left along its parent's axis (as `.grow()` does), drawn from the last frame until
/// the view notifies: for a heavy pane (an editor's form, the Explorer) beside something that redraws on its own. The
/// view's root should `.fill()`: it is laid out in the box this gives it, never measured.
///
/// # Use when
/// A heavy, self-contained view under a view that isn't cached itself. A cached view that redraws redraws every cached
/// view inside it, so caching pays only below an uncached one.
/// # Don't use when
/// The view's size depends on its content, or it holds a native viewport: a reused frame doesn't punch its hole.
pub fn cached_grow<V: gpui_kit::Render>(view: &gpui_kit::Entity<V>) -> AnyElement {
    view.clone().cached(gpui_kit::StyleRefinement::default().flex_1().min_w_0().min_h_0().flex().flex_col()).into_any_element()
}
