//! What sits over a 3D viewport (a native layer seen through a hole in the window, see [`crate::holes`]): the frame
//! that places it, chips, a segmented chip group, and text pills. Everything here is opaque (the popover surface with a
//! hairline), so it reads over any render, and occludes, so a click on it never reaches the viewport underneath.
//!
//! Layout ([`ViewportFrame`]): chips top left and top right, a stack of pills bottom left (none cuts another), one
//! pill bottom right, a message centred (at most 420 px wide). The slots take no rows from the render.

use std::rc::Rc;

use gpui_kit::component::button::{Button as KitButton, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, Size};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::menu_view::Dropdown;
use crate::theme::{Fg, Theme};
use crate::tokens::{Radius, Text};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Content = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The margin between the render's edge and what sits over it.
const MARGIN: f32 = 10.;

/// A viewport with what sits over it.
///
/// # Use when
/// A 3D preview: the viewport element is the body; chips, pills and a message go in the slots.
/// # Don't use when
/// Nothing is drawn under it: use a plain stack.
/// # Example
/// ```ignore
/// ViewportFrame::new("preview").body(viewport(&handle)).top_left(lighting_chip).bottom_left(stats_pill)
/// ```
#[derive(IntoElement)]
pub struct ViewportFrame {
    id: ElementId,
    body: Option<AnyElement>,
    top_left: Vec<AnyElement>,
    top_right: Vec<AnyElement>,
    bottom_left: Vec<AnyElement>,
    bottom_right: Option<AnyElement>,
    center: Option<AnyElement>,
}

impl ViewportFrame {
    pub fn new(id: impl Into<ElementId>) -> Self {
        ViewportFrame { id: id.into(), body: None, top_left: Vec::new(), top_right: Vec::new(), bottom_left: Vec::new(), bottom_right: None, center: None }
    }

    /// The render (a `viewport` element); it fills the frame.
    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body = Some(body.into_any_element());
        self
    }

    pub fn top_left(mut self, item: impl IntoElement) -> Self {
        self.top_left.push(item.into_any_element());
        self
    }

    pub fn top_right(mut self, item: impl IntoElement) -> Self {
        self.top_right.push(item.into_any_element());
        self
    }

    /// Stacked upwards in the order given (the first is highest).
    pub fn bottom_left(mut self, item: impl IntoElement) -> Self {
        self.bottom_left.push(item.into_any_element());
        self
    }

    pub fn bottom_right(mut self, item: impl IntoElement) -> Self {
        self.bottom_right = Some(item.into_any_element());
        self
    }

    /// A message centred on the render (or on the empty frame).
    pub fn center(mut self, item: impl IntoElement) -> Self {
        self.center = Some(item.into_any_element());
        self
    }
}

fn occluding(item: AnyElement) -> impl IntoElement {
    div().occlude().child(item)
}

impl RenderOnce for ViewportFrame {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut frame = div().id(self.id).relative().size_full().min_w_0().min_h_0().overflow_hidden();
        if let Some(body) = self.body {
            frame = frame.child(div().absolute().top_0().left_0().size_full().child(body));
        }
        if let Some(center) = self.center {
            frame = frame.child(
                div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().p(px(12.)).child(div().w_full().max_w(px(420.)).flex().justify_center().child(center)),
            );
        }
        if !self.top_left.is_empty() || !self.top_right.is_empty() {
            frame = frame.child(
                div()
                    .absolute()
                    .top(px(MARGIN))
                    .left(px(MARGIN))
                    .right(px(MARGIN))
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .child(div().flex().gap(px(6.)).children(self.top_left.into_iter().map(occluding)))
                    .child(div().flex_1())
                    .child(div().flex().gap(px(6.)).children(self.top_right.into_iter().map(occluding))),
            );
        }
        if !self.bottom_left.is_empty() || self.bottom_right.is_some() {
            frame = frame.child(
                div()
                    .absolute()
                    .bottom(px(MARGIN))
                    .left(px(MARGIN))
                    .right(px(MARGIN))
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(div().flex().flex_col().items_start().gap(px(4.)).min_w(px(120.)).flex_1().children(self.bottom_left.into_iter().map(|i| div().max_w_full().min_w_0().occlude().child(i))))
                    // The right pill gives way to the stack: at most half the width, its text truncated.
                    .children(self.bottom_right.map(|r| div().max_w(gpui_kit::relative(0.5)).min_w_0().flex_shrink(1.).occlude().child(r))),
            );
        }
        frame
    }
}

/// A button over the render: a label or an icon, and optionally a toggle state, a caret, a menu or a flyout.
///
/// # Use when
/// A control that acts on what the viewport shows (Frame, Joints, the lighting menu, pop out).
/// # Don't use when
/// The control sits in a pane's chrome: use `Button`, `IconButton` or `MenuButton`.
/// # Example
/// ```ignore
/// OverlayChip::new("joints", "Joints").toggled(show).tooltip("Draw the skeleton").on_click(|_, w, cx| …)
/// ```
#[derive(IntoElement)]
pub struct OverlayChip {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    tooltip: Option<SharedString>,
    toggled: Option<bool>,
    caret: bool,
    disabled: Option<SharedString>,
    on_click: Option<ClickHandler>,
    menu: Option<Rc<Vec<MenuEntry>>>,
    flyout: Option<(Content, f32)>,
    segment: bool,
}

impl OverlayChip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        OverlayChip {
            id: id.into(),
            label: label.into(),
            icon: None,
            tooltip: None,
            toggled: None,
            caret: false,
            disabled: None,
            on_click: None,
            menu: None,
            flyout: None,
            segment: false,
        }
    }

    /// Icon only; the label names it (and is its tooltip unless one is given).
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }

    /// A toggle: drawn selected while on.
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    pub fn caret(mut self) -> Self {
        self.caret = true;
        self
    }

    /// Greyed with the reason as its tooltip.
    pub fn disabled(mut self, reason: Option<impl Into<SharedString>>) -> Self {
        self.disabled = reason.map(Into::into);
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Opens a menu (arrows move, Enter picks, Esc closes).
    pub fn menu(mut self, entries: Vec<MenuEntry>) -> Self {
        self.menu = Some(Rc::new(entries));
        self.caret = true;
        self
    }

    /// Opens a flyout `width` px wide holding `content`, below the chip and aligned to its right edge.
    pub fn flyout(mut self, width: f32, content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.flyout = Some((Rc::new(content), width));
        self
    }

    /// Part of an [`OverlayGroup`]: no fill or frame of its own.
    fn segment(mut self) -> Self {
        self.segment = true;
        self
    }
}

fn chip_button(chip: &OverlayChip, cx: &App) -> KitButton {
    let p = &Theme::get(cx).palette;
    let fill = if chip.segment { Theme::hsla(p.overlay.with_alpha(0.)) } else { Theme::hsla(p.overlay) };
    let variant = ButtonCustomVariant::new(cx).color(fill).foreground(Theme::hsla(p.fg(Fg::Default))).hover(Theme::hsla(p.hover)).active(Theme::hsla(p.hover));
    let mut b = KitButton::new(chip.id.clone()).custom(variant).with_size(Size::Small).rounded(Radius::Sm.px());
    if !chip.segment {
        b = b.border_1().border_color(Theme::hsla(p.border));
    }
    if let Some(on) = chip.toggled {
        b = b.selected(on);
        if on {
            b = b.text_color(Theme::hsla(p.fg(Fg::Default))).bg(Theme::hsla(p.accent.with_alpha(0.35))).border_color(Theme::hsla(p.accent));
        }
    }
    b = match chip.icon {
        Some(icon) => b.icon(icon.kit()).accessibility_label(chip.label.clone()),
        None => b.label(chip.label.clone()),
    };
    if chip.caret {
        b = b.dropdown_caret(true);
    }
    let tip = chip.disabled.clone().or_else(|| chip.tooltip.clone()).or_else(|| chip.icon.map(|_| chip.label.clone()));
    if let Some(tip) = tip {
        b = b.tooltip(tip);
    }
    if chip.disabled.is_some() {
        b = b.disabled(true);
    }
    b
}

impl RenderOnce for OverlayChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut button = chip_button(&self, cx);
        if self.disabled.is_none()
            && let Some(entries) = self.menu.clone()
        {
            // The click handler opens the menu, which also lets UI Automation Invoke the button (see MenuButton).
            let handler = self.on_click.clone();
            let had_handler = handler.is_some();
            return Dropdown::new(self.id.clone(), entries, move |toggle| {
                let button = button.on_click(move |e, w, cx| {
                    if let Some(handler) = &handler {
                        handler(e, w, cx);
                    }
                    toggle(w, cx);
                });
                if had_handler { button } else { button.tab_stop(false) }.into_any_element()
            })
            .into_any_element();
        }
        if self.disabled.is_none()
            && let Some(handler) = self.on_click.clone()
        {
            button = button.on_click(move |e, w, cx| handler(e, w, cx));
        }
        if self.disabled.is_none()
            && let Some((content, width)) = self.flyout.clone()
        {
            if self.on_click.is_none() {
                button = button.on_click(|_, _, _| {}).tab_stop(false);
            }
            return Popover::new(SharedString::from(format!("{:?}-flyout", self.id)))
                .anchor(gpui_kit::Anchor::TopRight)
                .trigger(button)
                .content(move |_, window, cx| crate::tokens::motion::enter("flyout-enter", div().w(px(width)).flex().flex_col().gap(px(8.)).child(content(window, cx))))
                .into_any_element();
        }
        button.into_any_element()
    }
}

/// Chips joined into one: one fill, one frame, one disabled state ("First person | ▾").
///
/// # Use when
/// A toggle and its options belong together.
/// # Don't use when
/// The chips act on different things: put them side by side.
#[derive(IntoElement)]
pub struct OverlayGroup {
    id: ElementId,
    chips: Vec<OverlayChip>,
    tooltip: Option<SharedString>,
}

impl OverlayGroup {
    pub fn new(id: impl Into<ElementId>) -> Self {
        OverlayGroup { id: id.into(), chips: Vec::new(), tooltip: None }
    }

    pub fn chip(mut self, chip: OverlayChip) -> Self {
        self.chips.push(chip.segment());
        self
    }

    /// The group's tooltip (shown on a disabled group too).
    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }
}

impl RenderOnce for OverlayGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let mut row = div()
            .id(self.id)
            .flex()
            .items_center()
            .bg(Theme::hsla(p.overlay))
            .border_1()
            .border_color(Theme::hsla(p.border))
            .rounded(Radius::Sm.px())
            .overflow_hidden();
        let n = self.chips.len();
        for (i, chip) in self.chips.into_iter().enumerate() {
            row = row.child(chip);
            if i + 1 < n {
                row = row.child(div().w(px(1.)).h(px(16.)).bg(Theme::hsla(p.border)));
            }
        }
        if let Some(tip) = self.tooltip {
            row = row.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx));
        }
        row
    }
}

/// A line of text over the render: what is drawn, a warning count, "Loading…".
///
/// # Use when
/// Telling the user about the render without taking a row from it.
/// # Don't use when
/// The text is a control: use [`OverlayChip`].
#[derive(IntoElement)]
pub struct OverlayText {
    text: SharedString,
    mono: bool,
    lines: usize,
    tooltip: Option<SharedString>,
    id: Option<ElementId>,
    fg: Fg,
}

impl OverlayText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        OverlayText { text: text.into(), mono: false, lines: 1, tooltip: None, id: None, fg: Fg::Default }
    }

    /// Data (stats, file names, numbers).
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// Wraps to at most `lines`, then ends with an ellipsis (one line by default).
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines.max(1);
        self
    }

    pub fn fg(mut self, fg: Fg) -> Self {
        self.fg = fg;
        self
    }

    /// The whole text (or more) on hover; needs an id.
    pub fn tooltip(mut self, id: impl Into<ElementId>, tip: impl Into<SharedString>) -> Self {
        self.id = Some(id.into());
        self.tooltip = Some(tip.into());
        self
    }
}

impl RenderOnce for OverlayText {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let style = if self.mono { Text::MonoSmall } else { Text::Caption };
        let (size, line, weight, face) = style.metrics();
        let mut text = div()
            .text_size(size)
            .line_height(line)
            .font_weight(weight)
            .font_family(face.family())
            .text_color(Theme::hsla(p.fg(self.fg)))
            .min_w_0();
        text = if self.lines == 1 { text.truncate() } else { text.line_clamp(self.lines) };
        let body = div()
            .max_w_full()
            .px(px(6.))
            .py(px(2.))
            .bg(Theme::hsla(p.overlay))
            .border_1()
            .border_color(Theme::hsla(p.border))
            .rounded(Radius::Sm.px())
            .child(text.child(self.text.clone()));
        match (self.id, self.tooltip) {
            (Some(id), Some(tip)) => body
                .id(id.clone())
                .role(Role::Label)
                .aria_label(self.text)
                .test_support()
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                .into_any_element(),
            _ => body.into_any_element(),
        }
    }
}

/// Stories: the frame with every slot filled.
pub fn stories() -> crate::story::Stories {
    vec![crate::story::Story {
        name: "viewport/overlays",
        render: |_, _| {
            div()
                .w(px(560.))
                .h(px(320.))
                .child(
                    ViewportFrame::new("story-viewport")
                        .top_left(OverlayChip::new("story-light", "Morning").menu(vec![MenuEntry::item("Morning", |_, _| {}).checked(true)]))
                        .top_right(
                            OverlayGroup::new("story-fp")
                                .chip(OverlayChip::new("story-fp-toggle", "First person").toggled(true))
                                .chip(OverlayChip::new("story-fp-options", "First-person options").icon(Icon::ChevronDown)),
                        )
                        .top_right(OverlayChip::new("story-joints", "Joints").toggled(false))
                        .top_right(OverlayChip::new("story-frame", "Frame"))
                        .bottom_left(OverlayText::new("Loading…"))
                        .bottom_left(OverlayText::new("hands viewhands_a · gun gun_view (wpn uses vm_idle)").mono().lines(2))
                        .bottom_left(OverlayText::new("authored motion  ·  vm_idle.xanim_bin  ·  12,040 tris").mono())
                        .bottom_right(OverlayText::new("3 warnings").mono())
                        .center(OverlayText::new("Set previewModel (or model) to preview this animation.").lines(3)),
                )
                .into_any_element()
        },
    }]
}
