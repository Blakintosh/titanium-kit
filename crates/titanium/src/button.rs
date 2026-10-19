//! L2 buttons. Drawn by Titanium from tokens, so every state comes from the theme and nothing outside
//! can restyle one.

use std::rc::Rc;

use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};

use crate::focus::FocusRing as _;
use crate::icon::Icon;
use crate::theme::{Fg, Intent, Theme};
use crate::tokens::{ControlSize, Radius, Width};

/// The kinds. A dialog has exactly one `Primary`. `Link` is for names that open something (asset names: mono).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
    /// Text in the accent colour that goes somewhere (the parent an asset is based on, an asset in a list):
    /// underlined on hover, no frame.
    Link,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A text button.
///
/// # Use when
/// The action has a short verb label ("Build", "Rename…", "Copy log").
/// # Don't use when
/// The control is icon-only (use [`IconButton`]) or toggles state (use `ToggleButton`).
/// # Example
/// ```ignore
/// Button::new("build", "Build").kind(ButtonKind::Primary).on_click(|_, _, cx| …)
/// ```
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    kind: ButtonKind,
    size: ControlSize,
    icon: Option<Icon>,
    disabled: Option<SharedString>,
    busy: bool,
    full_width: bool,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
    width: Option<Width>,
    hint: Option<SharedString>,
    grab: bool,
    show_reason: bool,
    intent: Option<Intent>,
    name: Option<SharedString>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Button {
            id: id.into(),
            label: label.into(),
            kind: ButtonKind::default(),
            size: ControlSize::default(),
            icon: None,
            disabled: None,
            busy: false,
            full_width: false,
            tooltip: None,
            on_click: None,
            width: None,
            hint: None,
            grab: false,
            show_reason: false,
            intent: None,
            name: None,
        }
    }
    /// A ghost or link button that shows a state as well as acting on it draws its text and icon in that state's
    /// intent: the status bar's amber problem count ("⚠ 12", `Intent::Caution`). Other kinds keep their own colours.
    pub fn intent(mut self, intent: Intent) -> Self {
        self.intent = Some(intent);
        self
    }
    /// The accessible name, when the label alone doesn't say what the button is (a count: "12" is "Problems").
    pub fn accessible_name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }
    /// A fixed width (a title bar's command box): the label takes what the icon and hint leave, cut short with "…".
    pub fn width(mut self, width: Width) -> Self {
        self.width = Some(width);
        self
    }
    /// A faint trailing word at the button's right end, such as the key that also does it ("Ctrl+P").
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    /// Take the row's remaining width (the Build split in the steps column).
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
    /// The keyboard goes to this button when it is drawn with `now` true (after the thing it replaces went away).
    pub fn focus_now(mut self, now: bool) -> Self {
        self.grab = now;
        self
    }
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }
    pub(crate) fn current_kind(&self) -> ButtonKind {
        self.kind
    }
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Disables the button. The tooltip stays what it is (its name and shortcut); the reason goes to accessibility as
    /// the description, so a screen reader still says why. [`Button::show_reason`] puts it in the tooltip too.
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }
    /// A disabled button also shows its reason as the tooltip. Only for a button nothing else explains, like a
    /// dialog's blocked primary ("Fix 1 blocker to publish"); a control whose reason is obvious (Paste with an empty
    /// clipboard) stays quiet.
    pub fn show_reason(mut self) -> Self {
        self.show_reason = true;
        self
    }
    /// Explains what the button does when that isn't obvious from its label (a disabled reason still wins).
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    /// Work is running: the button ignores clicks and says so.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let stretch = self.width.is_some() || self.hint.is_some();
        let mut content = div().flex().items_center().gap(px(6.)).children(self.icon.map(|icon| icon.small()));
        if stretch {
            let subtle = Theme::get(cx).palette.fg(Fg::Subtle);
            let (hint_size, hint_line, _, _) = crate::tokens::Text::Caption.metrics();
            content = content
                .w_full()
                .min_w_0()
                .child(div().flex_1().min_w_0().truncate().child(self.label.clone()))
                .children(self.hint.map(|h| {
                    div()
                        .flex_none()
                        .text_size(hint_size)
                        .line_height(hint_line)
                        .font_weight(gpui_kit::FontWeight::NORMAL)
                        .text_color(Theme::hsla(subtle))
                        .child(h)
                }));
        } else {
            content = content.child(self.label.clone());
        }
        if let Some(intent) = self.intent.filter(|_| matches!(self.kind, ButtonKind::Ghost | ButtonKind::Link)) {
            content = content.text_color(Theme::hsla(Theme::get(cx).palette.intent(intent)));
        }
        let grow = self.full_width || self.width.is_some();
        let disabled = self.disabled;
        let tip = if self.show_reason { disabled.clone().or(self.tooltip) } else { self.tooltip };
        let name = self.name.unwrap_or(self.label);
        let button = chrome(self.id, name, self.kind, self.size, false, grow, disabled, tip, self.busy, self.grab, self.on_click, content, true, window, cx);
        match self.width {
            Some(w) => div().flex().flex_none().w(px(w.px())).child(button).into_any_element(),
            None => button.into_any_element(),
        }
    }
}

/// An icon-only button. The label is required: it becomes the tooltip and the accessible name.
///
/// # Use when
/// The action is well known by its glyph (close, more, add) and space is tight.
/// # Don't use when
/// The action needs words to be understood: use [`Button`] with an icon.
/// # Example
/// ```ignore
/// IconButton::new("close", Icon::Close, "Close")
/// ```
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    kind: ButtonKind,
    size: ControlSize,
    disabled: Option<SharedString>,
    on_click: Option<ClickHandler>,
    tooltip: Option<SharedString>,
    tab_stop: bool,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Self {
        IconButton {
            id: id.into(),
            icon,
            label: label.into(),
            kind: ButtonKind::Ghost,
            size: ControlSize::default(),
            disabled: None,
            on_click: None,
            tooltip: None,
            tab_stop: true,
        }
    }
    /// Whether Tab stops here (default yes). Off for a button that sits inside a field and has a keyboard shortcut or
    /// command of its own; a click and a screen reader's Invoke still work.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }
    /// What hovering says, when it isn't the accessible name ("Dismiss (Esc)" for "Dismiss message").
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let content = div().flex().items_center().justify_center().child(self.icon.small());
        let tip = self.tooltip.clone();
        chrome(self.id, self.label, self.kind, self.size, true, false, self.disabled, tip, false, false, self.on_click, content, self.tab_stop, window, cx)
    }
}

/// The shared button frame: colours per kind and state, hit area, focus ring, tooltip, accessibility.
#[allow(clippy::too_many_arguments)]
fn chrome(
    id: ElementId,
    label: SharedString,
    kind: ButtonKind,
    size: ControlSize,
    square: bool,
    grow: bool,
    disabled: Option<SharedString>,
    tip: Option<SharedString>,
    busy: bool,
    grab: bool,
    on_click: Option<ClickHandler>,
    content: impl IntoElement,
    tab_stop: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    crate::chase_hints::element(&id, None, Some(disabled.is_some()));
    let focus = crate::focus::handle(&id, disabled.is_none() && tab_stop, window, cx);
    if grab && disabled.is_none() && !focus.is_focused(window) {
        let focus = focus.clone();
        window.defer(cx, move |window, cx| focus.focus(window, cx));
    }
    let p = &Theme::get(cx).palette;
    let (bg, fg, border, hover) = match kind {
        ButtonKind::Primary => (Some(p.accent), p.on(Intent::Accent), None, p.accent.with_alpha(0.88)),
        ButtonKind::Danger => (Some(p.danger), p.on(Intent::Danger), None, p.danger.with_alpha(0.88)),
        ButtonKind::Secondary => (Some(p.raised), p.fg(Fg::Default), Some(p.border_strong), p.hover),
        ButtonKind::Ghost => (None, p.fg(Fg::Muted), None, p.hover),
        ButtonKind::Link => (None, p.accent, None, p.hover.with_alpha(0.)),
    };
    let link = kind == ButtonKind::Link;
    let (text_size, line, _, face) = size.text().metrics();
    let height = size.height();
    let inert = disabled.is_some() || busy;

    let mut el = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .test_support()
        .track_focus(&focus)
            .focus_ring(cx)
        .flex()
        .items_center()
        .justify_center()
        .h(height)
        .min_w(px(24.))
        .rounded(Radius::Sm.px())
        .text_size(text_size)
        .line_height(line)
        .font_weight(if link { gpui_kit::FontWeight::NORMAL } else { gpui_kit::FontWeight::MEDIUM })
        .font_family(if link { crate::tokens::Text::Mono.family() } else { face.family() })
        .whitespace_nowrap()
        .text_color(Theme::hsla(fg))
                .child(content);

    el = if square { el.w(height) } else if link { el.px(px(2.)) } else { el.px(size.pad_x()) };
    el = if grow { el.flex_1() } else { el.flex_none() };
    if let Some(bg) = bg {
        el = el.bg(Theme::hsla(bg));
    }
    if let Some(border) = border {
        el = el.border_1().border_color(Theme::hsla(border));
    }

    // An icon-only control names itself. A disabled one keeps that tooltip (its name and shortcut); the reason is
    // only its accessible description.
    let tooltip = tip.or_else(|| square.then(|| label.clone()));
    if let Some(tip) = tooltip {
        el = el.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
    }
    if let Some(reason) = disabled {
        el = el.opacity(0.45).aria_description(reason);
    } else {
        let hover = Theme::hsla(hover);
        el = if link { el.cursor_pointer().hover(|s| s.underline()) } else { el.cursor_pointer().hover(move |s| s.bg(hover)) };
        if !inert && let Some(handler) = on_click {
            let keyboard = handler.clone();
            el = el.on_click(move |event, window, cx| handler(event, window, cx)).on_key_down(move |event, window, cx| {
                if crate::focus::is_press(event, &["enter", "space"]) {
                    cx.stop_propagation();
                    keyboard(&ClickEvent::default(), window, cx);
                }
            });
        }
    }
    el
}

/// Kinds × sizes × states, for the gallery and the snapshots.
pub fn stories() -> crate::story::Stories {
    use crate::primitives::{hstack, vstack};
    use crate::story::Story;
    use crate::tokens::Space;
    use gpui_kit::IntoElement as _;

    let mut stories = vec![
        Story {
            name: "button/kinds",
            render: |_, _| {
                hstack()
                    .gap(Space::S2)
                    .child(Button::new("primary", "Build").kind(ButtonKind::Primary).icon(Icon::Build))
                    .child(Button::new("secondary", "Rename…"))
                    .child(Button::new("ghost", "Copy log").kind(ButtonKind::Ghost))
                    .child(Button::new("danger", "Delete project").kind(ButtonKind::Danger))
                    .into_any_element()
            },
        },
        Story {
            name: "button/sizes",
            render: |_, _| {
                hstack()
                    .gap(Space::S2)
                    .child(Button::new("compact", "Compact").size(ControlSize::Compact))
                    .child(Button::new("default", "Default"))
                    .child(Button::new("large", "Large").size(ControlSize::Large))
                    .into_any_element()
            },
        },
        Story {
            name: "button/command-box",
            render: |_, _| {
                hstack()
                    .gap(Space::S2)
                    .child(
                        Button::new("command-box", "Go to asset or command")
                            .kind(ButtonKind::Ghost)
                            .icon(Icon::Search)
                            .width(crate::tokens::Width::FieldMedium)
                            .hint("Ctrl+P"),
                    )
                    .into_any_element()
            },
        },
        Story {
            name: "button/states",
            render: |_, _| {
                hstack()
                    .gap(Space::S2)
                    .child(Button::new("busy", "Creating…").kind(ButtonKind::Primary).busy(true))
                    .child(
                        Button::new("disabled", "Publish update")
                            .kind(ButtonKind::Primary)
                            .disabled("Fix 1 blocker to publish"),
                    )
                    .into_any_element()
            },
        },
        Story {
            name: "button/click-count",
            render: |window, cx| {
                let count = window.use_keyed_state("click-count", cx, |_, _| 0usize);
                let n = *count.read(cx);
                hstack()
                    .gap(Space::S2)
                    .child(Button::new("count", format!("Clicked {n} times")).kind(ButtonKind::Primary).on_click(
                        move |_, _, cx| {
                            count.update(cx, |n, cx| {
                                *n += 1;
                                cx.notify();
                            })
                        },
                    ))
                    .into_any_element()
            },
        },
        Story {
            name: "icon-button/all",
            render: |_, _| {
                vstack()
                    .gap(Space::S2)
                    .child(
                        hstack()
                            .gap(Space::S1)
                            .child(IconButton::new("close", Icon::Close, "Close"))
                            .child(IconButton::new("more", Icon::More, "Project actions"))
                            .child(IconButton::new("add", Icon::Plus, "Pin a program").kind(ButtonKind::Secondary))
                            .child(
                                IconButton::new("search", Icon::Search, "Find in log").disabled("No build output yet"),
                            ),
                    )
                    .into_any_element()
            },
        },
    ];
    stories.extend(state_stories());
    stories
}

/// A ghost button that shows a state (the amber problem count) and the history pair with one side idle.
fn state_stories() -> crate::story::Stories {
    use crate::primitives::hstack;
    use crate::story::Story;
    use crate::tokens::Space;
    use gpui_kit::IntoElement as _;

    vec![
        Story {
            name: "button/intent",
            render: |_, _| {
                hstack()
                    .gap(Space::S2)
                    .child(
                        Button::new("problems", "1,204")
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Compact)
                            .icon(Icon::Warning)
                            .intent(crate::theme::Intent::Caution)
                            .accessible_name("Problems")
                            .tooltip("Show the assets with problems"),
                    )
                    .child(Button::new("errors", "3 errors").kind(ButtonKind::Ghost).icon(Icon::Error).intent(crate::theme::Intent::Danger))
                    .into_any_element()
            },
        },
        Story {
            name: "button/history",
            render: |_, _| {
                hstack()
                    .gap(Space::S1)
                    .child(IconButton::new("undo", Icon::Undo, "Undo").tooltip("Undo (Ctrl+Z)"))
                    .child(IconButton::new("redo", Icon::Redo, "Redo").tooltip("Redo (Ctrl+Shift+Z or Ctrl+Y)").disabled("Nothing to redo"))
                    .into_any_element()
            },
        },
    ]
}
