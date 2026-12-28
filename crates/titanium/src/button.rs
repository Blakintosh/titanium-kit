//! L2 buttons. Drawn by Titanium from tokens, so every state comes from the theme and nothing outside
//! can restyle one.

use std::rc::Rc;

use gpui_kit::{
    App, BoxShadow, ClickEvent, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};

use crate::color::Oklch;
use crate::icon::Icon;
use crate::theme::{Fg, Intent, Palette, Theme};
use crate::tokens::{ControlSize, Radius, Space, Width};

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
    picker: bool,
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
            picker: false,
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
    /// The label is the current choice and the button opens a picker to change it: the same ▾ a menu's button has.
    pub fn picker(mut self) -> Self {
        self.picker = true;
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
    pub(crate) fn is_disabled(&self) -> bool {
        self.disabled.is_some()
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
        // A glyph carries its own sidebearing. Shift the group two pixels towards it, keeping
        // the label gap, overall width and busy-state centre unchanged.
        let mut content = div().flex().items_center().gap(Space::S1_5.px());
        if let Some(icon) = self.icon {
            if !stretch && !matches!(self.kind, ButtonKind::Link) {
                content = content.ml(-Space::S0_5.px()).mr(Space::S0_5.px());
            }
            content = content.child(div().flex_none().flex().items_center().child(icon.small()));
        }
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
        if self.picker {
            // The text a menu's button has at every size, so the two line up in a form.
            let (size, line, _, _) = crate::tokens::Text::Body.metrics();
            content = content.text_size(size).line_height(line).child(div().flex_none().opacity(0.75).child(Icon::ChevronDown.small()));
        }
        if let Some(intent) = self.intent.filter(|_| matches!(self.kind, ButtonKind::Ghost | ButtonKind::Link) && self.disabled.is_none()) {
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

/// The lightness step between a control's states: hover is a notch off rest, pressed a notch the other way.
const NOTCH: f32 = 0.03;

/// `c` moved `steps` notches along the lightness scale (negative is deeper).
pub(crate) fn notch(c: Oklch, steps: f32) -> Oklch {
    Oklch { l: (c.l + NOTCH * steps).clamp(0., 1.), ..c }
}

/// The fill a pressed neutral control sinks to: into the card in a dark theme (below `raised`, so the control reads as
/// pushed in), a notch past `hover` in a light one.
pub(crate) fn pressed_fill(p: &Palette, dark: bool) -> Oklch {
    if dark { p.card } else { notch(p.hover, -1.) }
}

/// The top highlight on a filled control (an accent or danger button, a checked box): brighter than a raised
/// control's specular edge, because it sits on a saturated fill. None under a contrast theme.
pub(crate) fn fill_highlight(cx: &App) -> Option<BoxShadow> {
    (!crate::theme::forced_colors(cx)).then(|| BoxShadow {
        color: gpui_kit::hsla(0., 0., 1., 0.16),
        offset: gpui_kit::point(px(0.), px(2.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    })
}

/// One state's colours.
#[derive(Clone, Copy)]
struct Look {
    bg: Hsla,
    border: Hsla,
    fg: Hsla,
}

/// A kind's looks at rest, under the pointer, pressed and disabled, and what it wears at rest (its specular edge or
/// contact shadow; a press and a disabled control drop it).
struct Looks {
    rest: Look,
    hover: Look,
    pressed: Look,
    disabled: Look,
    wear: Vec<BoxShadow>,
}

fn looks(kind: ButtonKind, p: &Palette, dark: bool, cx: &App) -> Looks {
    let clear = gpui_kit::transparent_black();
    let flat = Look { bg: clear, border: clear, fg: p.subtle.hsla() };
    // A filled kind draws its border in its own fill, so the top highlight shows one pixel below it.
    let filled = |fill: Oklch, on: Oklch| {
        let mut wear: Vec<BoxShadow> = if dark { Vec::new() } else { crate::elevation::control(cx) };
        wear.extend(fill_highlight(cx));
        let look = |bg: Oklch| Look { bg: bg.hsla(), border: bg.hsla(), fg: on.hsla() };
        Looks {
            rest: look(fill),
            hover: look(notch(fill, 1.)),
            pressed: look(notch(fill, -1.)),
            disabled: Look { bg: p.hover.hsla(), border: p.hover.hsla(), fg: p.subtle.hsla() },
            wear,
        }
    };
    match kind {
        ButtonKind::Primary => filled(p.accent, p.on(Intent::Accent)),
        ButtonKind::Danger => filled(p.danger, p.on(Intent::Danger)),
        ButtonKind::Secondary => Looks {
            rest: Look { bg: p.raised.hsla(), border: p.border.hsla(), fg: p.fg.hsla() },
            hover: Look { bg: p.hover.hsla(), border: p.border_strong.hsla(), fg: p.fg.hsla() },
            pressed: Look { bg: pressed_fill(p, dark).hsla(), border: p.border_strong.hsla(), fg: p.fg.hsla() },
            disabled: Look { bg: p.raised.hsla(), border: p.border.hsla(), fg: p.subtle.hsla() },
            wear: crate::elevation::control(cx),
        },
        // A whisper of fill under the pointer, the stronger neutral wash while pressed.
        ButtonKind::Ghost => Looks {
            rest: Look { bg: clear, border: clear, fg: p.muted.hsla() },
            hover: Look { bg: crate::primitives::whisper(cx), border: clear, fg: p.fg.hsla() },
            pressed: Look { bg: crate::primitives::neutral_wash(cx), border: clear, fg: p.fg.hsla() },
            disabled: flat,
            wear: Vec::new(),
        },
        ButtonKind::Link => Looks {
            rest: Look { bg: clear, border: clear, fg: p.accent.hsla() },
            hover: Look { bg: clear, border: clear, fg: p.accent.hsla() },
            pressed: Look { bg: clear, border: clear, fg: notch(p.accent, -2.).hsla() },
            disabled: flat,
            wear: Vec::new(),
        },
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
    let theme = Theme::get(cx);
    let (p, dark) = (theme.palette, theme.id.is_dark());
    let l = looks(kind, &p, dark, cx);
    let link = kind == ButtonKind::Link;
    let (text_size, line, _, face) = size.text().metrics();
    let height = size.height();
    let off = disabled.is_some();
    let inert = off || busy;
    // The focus ring is the always-present 1 px border in the accent. Hover and press restyle that border too, and GPUI
    // applies them after focus, so the ring is decided here and every state keeps it. On a filled kind the accent
    // would vanish into the fill, so the ring there is the text colour.
    let ring = disabled.is_none() && focus.is_focused(window) && window.last_input_was_keyboard();
    let ring_color = if matches!(kind, ButtonKind::Primary | ButtonKind::Danger) { p.fg } else { p.accent };
    let ring_color = ring_color.hsla();
    let edge = move |look: Look| if ring { ring_color } else { look.border };
    let rest = if disabled.is_some() { l.disabled } else { l.rest };
    // An icon-only control names itself. A disabled one keeps that tooltip (its name and shortcut); the reason is
    // only its accessible description. The tip follows the text drawn now even while it is up (`tooltip::live`).
    let tooltip = tip.or_else(|| square.then(|| label.clone())).map(|tip| crate::tooltip::live(&id, tip, window));

    let mut el = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .test_support()
        .track_focus(&focus)
        .flex()
        .items_center()
        .justify_center()
        .h(height)
        .min_w(px(24.))
        .rounded(Radius::Sm.px())
        .border_1()
        .border_color(edge(rest))
        .bg(rest.bg)
        .text_size(text_size)
        .line_height(line)
        .font_weight(if link { gpui_kit::FontWeight::NORMAL } else { gpui_kit::FontWeight::MEDIUM })
        .font_family(if link { crate::tokens::Text::Mono.family() } else { face.family() })
        .whitespace_nowrap()
        .text_color(rest.fg)
        .child(content);
    if disabled.is_none() && !l.wear.is_empty() {
        el = el.shadow(l.wear);
    }

    el = if square { el.w(height) } else if link { el.px(px(2.)) } else { el.px(size.pad_x()) };
    el = if grow { el.flex_1() } else { el.flex_none() };

    if let Some(tooltip) = tooltip {
        el = el.tooltip(tooltip);
    }
    if let Some(reason) = disabled {
        el = el.aria_description(reason);
    } else {
        let (hover, pressed) = (l.hover, l.pressed);
        let (hover_edge, pressed_edge) = (edge(hover), edge(pressed));
        el = el.cursor_pointer().hover(move |s| {
            let s = s.bg(hover.bg).border_color(hover_edge).text_color(hover.fg);
            if link { s.underline() } else { s }
        });
        if !inert {
            // Pressed: a notch deeper for as long as the button is held, and the specular edge gone, so it reads as
            // pushed in. Nothing moves.
            el = el.active(move |s| {
                let s = s.bg(pressed.bg).border_color(pressed_edge).text_color(pressed.fg).shadow(Vec::new());
                if link { s.underline() } else { s }
            });
        }
        if !inert && let Some(handler) = on_click {
            let keyboard = handler.clone();
            // Enter and Space act on the key's press, below. GPUI also turns their release on a focused element with
            // a click handler into a keyboard click, so that one is dropped or each key would act twice (T-041). A
            // pointer click and UI Automation's Invoke arrive as mouse clicks and still act.
            el = el
                .on_click(move |event, window, cx| {
                    if !event.is_keyboard() {
                        handler(event, window, cx);
                    }
                })
                .on_key_down(move |event, window, cx| {
                    if crate::focus::is_press(event, &["enter", "space"]) {
                        cx.stop_propagation();
                        keyboard(&ClickEvent::default(), window, cx);
                    }
                });
        }
    }
    crate::focus::Control::control(el, off)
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
                    .child(Button::new("link", "ar_standard_mp").kind(ButtonKind::Link))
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
                            .child(IconButton::new("build", Icon::Build, "Build").kind(ButtonKind::Primary))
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

/// Busy and disabled in every kind, a ghost button that shows a state (the amber problem count), and the history pair
/// with one side idle.
fn state_stories() -> crate::story::Stories {
    use crate::primitives::{hstack, vstack};
    use crate::story::Story;
    use crate::tokens::Space;
    use gpui_kit::IntoElement as _;

    vec![
        Story {
            name: "button/states",
            render: |_, _| {
                vstack()
                    .gap(Space::S2)
                    .child(
                        hstack()
                            .gap(Space::S2)
                            .child(Button::new("busy", "Creating…").kind(ButtonKind::Primary).busy(true))
                            .child(
                                Button::new("disabled", "Publish update")
                                    .kind(ButtonKind::Primary)
                                    .disabled("Fix 1 blocker to publish"),
                            ),
                    )
                    // Disabled is flat in every kind: no edge, no shadow, the text subtle.
                    .child(
                        hstack()
                            .gap(Space::S2)
                            .child(Button::new("off-secondary", "Rename…").disabled("Select an asset"))
                            .child(Button::new("off-ghost", "Copy log").kind(ButtonKind::Ghost).disabled("No log yet"))
                            .child(Button::new("off-danger", "Delete project").kind(ButtonKind::Danger).disabled("The project is open"))
                            .child(Button::new("off-link", "ar_standard_mp").kind(ButtonKind::Link).disabled("Not in this mod")),
                    )
                    .into_any_element()
            },
        },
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
