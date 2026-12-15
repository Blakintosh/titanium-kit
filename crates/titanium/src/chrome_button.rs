//! The plain button inside Titanium's composite controls (menu triggers, split-button carets, menu-bar names,
//! flyout and toolbar chips, viewport chips). It replaces GPUI Kit's styled `Button` there with the same looks, drawn
//! from Titanium's palette over base's `Button` (which owns the role, the name, focus, the click and Enter/Space).
//!
//! Screens use `button::Button` and `IconButton`; this one is crate-internal.

use std::rc::Rc;

use gpui_kit::base::{Button as BaseButton, Selectable, StyledExt as _};
use gpui_kit::{
    App, BoxShadow, ClickEvent, ElementId, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    Pixels, RenderOnce, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div, px, relative,
};

use crate::button::{fill_highlight, notch, pressed_fill};
use crate::color::Oklch;
use crate::icon::{Icon, IconView};
use crate::theme::{Palette, Theme};
use crate::tokens::Radius;

/// How big a control is: the heights the composite controls use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Size {
    XSmall,
    Small,
    #[default]
    Medium,
    Large,
}

/// A colour set of the caller's own (a chip on a viewport, a flyout's quiet trigger).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Colors {
    pub color: Hsla,
    pub foreground: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
}

#[derive(Clone, Copy, Debug)]
enum Variant {
    /// Bordered on the input fill (`.outline()`).
    Outline,
    Primary,
    Danger,
    Ghost,
    Custom(Colors),
}

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Press = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct ChromeButton {
    id: ElementId,
    variant: Variant,
    size: Size,
    icon: Option<IconView>,
    label: Option<SharedString>,
    caret: bool,
    selected: bool,
    disabled: bool,
    tooltip: Option<SharedString>,
    name: Option<SharedString>,
    radius: Option<Pixels>,
    tab_stop: bool,
    on_click: Option<Click>,
    on_press: Option<Press>,
    style: StyleRefinement,
}

impl ChromeButton {
    pub(crate) fn new(id: impl Into<ElementId>) -> Self {
        ChromeButton {
            id: id.into(),
            variant: Variant::Outline,
            size: Size::Medium,
            icon: None,
            label: None,
            caret: false,
            selected: false,
            disabled: false,
            tooltip: None,
            name: None,
            radius: None,
            tab_stop: true,
            on_click: None,
            on_press: None,
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn ghost(mut self) -> Self {
        self.variant = Variant::Ghost;
        self
    }

    pub(crate) fn outline(mut self) -> Self {
        self.variant = Variant::Outline;
        self
    }

    pub(crate) fn primary(mut self) -> Self {
        self.variant = Variant::Primary;
        self
    }

    pub(crate) fn danger(mut self) -> Self {
        self.variant = Variant::Danger;
        self
    }

    pub(crate) fn custom(mut self, colors: Colors) -> Self {
        self.variant = Variant::Custom(colors);
        self
    }

    pub(crate) fn with_size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn icon(mut self, icon: impl Into<IconView>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub(crate) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A ▾ after the label: the button opens a menu.
    pub(crate) fn dropdown_caret(mut self, caret: bool) -> Self {
        self.caret = caret;
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// The name assistive technology reads, when the label doesn't say enough (or there is none).
    pub(crate) fn accessibility_label(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub(crate) fn rounded(mut self, radius: Pixels) -> Self {
        self.radius = Some(radius);
        self
    }

    pub(crate) fn tab_stop(mut self, stop: bool) -> Self {
        self.tab_stop = stop;
        self
    }

    pub(crate) fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub(crate) fn on_mouse_down(mut self, _: MouseButton, handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }
}

impl Styled for ChromeButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Selectable for ChromeButton {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

/// One state's colours.
#[derive(Clone, Copy)]
struct Look {
    bg: Hsla,
    border: Hsla,
    fg: Hsla,
}

fn alpha(c: Hsla, a: f32) -> Hsla {
    Hsla { a: c.a * a, ..c }
}

struct Looks {
    normal: Look,
    hover: Look,
    active: Look,
    selected: Look,
    disabled: Look,
    bordered: bool,
    /// What the button wears at rest: the raised control's specular edge or contact shadow, a filled button's top
    /// highlight. A press and a disabled button drop it.
    wear: Vec<BoxShadow>,
}

impl Looks {
    /// A caller's own colours keep the border the caller gave (a viewport chip's rim) under the pointer and pressed.
    fn keeping(mut self, variant: Variant, border: Option<Hsla>) -> Self {
        if let (Variant::Custom(_), Some(edge)) = (variant, border) {
            self.hover.border = edge;
            self.active.border = edge;
            self.selected.border = edge;
        }
        self
    }
}

/// The same grammar as `button::Button`: a raised outline over the raised fill with a quiet hairline, a notch lighter
/// under the pointer and a notch deeper while pressed; a ghost a whisper of fill; a filled kind its own colour a notch
/// either way. Disabled is flat with subtle text.
fn looks(variant: Variant, p: &Palette, dark: bool, cx: &App) -> Looks {
    let clear = Hsla::transparent_black();
    let fg = p.fg.hsla();
    let subtle = p.subtle.hsla();
    match variant {
        Variant::Outline => {
            let active = Look { bg: pressed_fill(p, dark).hsla(), border: p.border_strong.hsla(), fg };
            Looks {
                normal: Look { bg: p.raised.hsla(), border: p.border.hsla(), fg },
                hover: Look { bg: p.hover.hsla(), border: p.border_strong.hsla(), fg },
                active,
                selected: active,
                disabled: Look { bg: p.raised.hsla(), border: p.border.hsla(), fg: subtle },
                bordered: true,
                wear: crate::elevation::control(cx),
            }
        }
        Variant::Ghost => {
            Looks {
                normal: Look { bg: clear, border: clear, fg },
                hover: Look { bg: crate::primitives::whisper(cx), border: clear, fg },
                active: Look { bg: crate::primitives::neutral_wash(cx), border: clear, fg },
                selected: Look { bg: p.hover.hsla(), border: clear, fg },
                disabled: Look { bg: clear, border: clear, fg: subtle },
                bordered: false,
                wear: Vec::new(),
            }
        }
        Variant::Primary => filled(p.accent, p.on_accent, p, dark, cx),
        Variant::Danger => filled(p.danger, p.on_intent, p, dark, cx),
        Variant::Custom(c) => Looks {
            normal: Look { bg: alpha(c.color, 0.2), border: c.color, fg: c.foreground },
            hover: Look { bg: c.hover, border: c.color, fg: c.foreground },
            active: Look { bg: c.active, border: c.color, fg: c.foreground },
            selected: Look { bg: c.active, border: c.color, fg: c.foreground },
            disabled: Look { bg: alpha(c.color, 0.15), border: alpha(c.color, 0.15), fg: subtle },
            bordered: false,
            wear: Vec::new(),
        },
    }
}

/// A filled kind (the accent, danger): its own colour, a notch lighter under the pointer and a notch deeper pressed,
/// with the top highlight. Matches `button::Button`'s filled kinds, so a split button's caret is the same button.
fn filled(fill: Oklch, on: Oklch, p: &Palette, dark: bool, cx: &App) -> Looks {
    let look = |bg: Oklch| Look { bg: bg.hsla(), border: bg.hsla(), fg: on.hsla() };
    let mut wear: Vec<BoxShadow> = if dark { Vec::new() } else { crate::elevation::control(cx) };
    wear.extend(fill_highlight(cx));
    Looks {
        normal: look(fill),
        hover: look(notch(fill, 1.)),
        active: look(notch(fill, -1.)),
        selected: look(notch(fill, -1.)),
        disabled: Look { bg: p.hover.hsla(), border: p.hover.hsla(), fg: p.subtle.hsla() },
        // Bordered in its own fill, so the highlight shows one pixel below the border, as on `Button`.
        bordered: true,
        wear,
    }
}

impl RenderOnce for ChromeButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let l = looks(self.variant, &p, dark, cx).keeping(self.variant, self.style.border_color);
        let (disabled, selected) = (self.disabled, self.selected);
        let has_text = self.label.is_some();
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let focused = focus.is_focused(window);
        let instance = self.style.clone();
        let name = self.name.clone().or_else(|| self.label.clone());

        let mut root = BaseButton::new(self.id.clone()).cursor_default().flex().flex_shrink_0().items_center().justify_center();
        root = if has_text {
            match self.size {
                Size::XSmall => root.h_5().px_1(),
                Size::Small => root.h_6().px_2(),
                Size::Medium => root.h_8().px_2p5(),
                Size::Large => root.h_8().px_3(),
            }
        } else {
            match self.size {
                Size::XSmall => root.size_5(),
                Size::Small => root.size_6(),
                Size::Medium | Size::Large => root.size_8(),
            }
        };
        root = root.rounded(self.radius.unwrap_or(Radius::Sm.px()));
        if l.bordered {
            root = root.border_1();
        }
        if !disabled && !selected {
            let hover = l.hover;
            root = root.border_color(l.normal.border).bg(l.normal.bg).text_color(l.normal.fg);
            if !l.wear.is_empty() {
                root = root.shadow(l.wear.clone());
            }
            root = root.hover(move |s| s.bg(hover.bg).border_color(hover.border).text_color(hover.fg));
        }
        if !disabled {
            // Pressed, selected or not: a notch deeper while held, the specular edge gone. Instant, and nothing moves.
            let active = l.active;
            root = root.active(move |s| s.bg(active.bg).border_color(active.border).text_color(active.fg).shadow(Vec::new()));
        }
        root = root.line_height(relative(1.25));
        let root = root.refine_style(&instance);

        let (gap, icon_size, caret_size) = match self.size {
            Size::XSmall => (px(4.), px(12.), px(12.)),
            Size::Small => (px(4.), px(14.), px(14.)),
            Size::Medium => (px(8.), px(16.), px(16.)),
            Size::Large => (px(8.), px(24.), px(16.)),
        };
        let mut content = div()
            .id("label")
            .flex()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .items_center()
            .justify_center()
            .gap(gap);
        // The scale's sizes, never rem steps: a title bar button reads at the same size as the labels around it.
        let (size, line, _, _) = if self.size == Size::XSmall { crate::tokens::Text::Caption } else { crate::tokens::Text::Body }.metrics();
        content = content.text_size(size).line_height(line);
        let has_content = self.icon.is_some() || has_text;
        if let Some(icon) = self.icon {
            content = content.child(icon.sized(icon_size));
        }
        if let Some(label) = self.label {
            content = content.child(div().min_w_0().whitespace_nowrap().text_ellipsis().child(label));
        }
        if self.caret {
            if has_content {
                content = content.justify_between();
            }
            content = content.child(Icon::ChevronDown.view().sized(caret_size).text_color(alpha(l.normal.fg, 0.75)));
        }

        let (sel, off) = (l.selected, l.disabled);
        let instance_sel = instance.clone();
        let instance_off = instance.clone();
        let mut root = root
            .selected(selected)
            .disabled(disabled)
            .styles(move |styles| {
                styles
                    .selected(|s| {
                        s.bg(sel.bg).border_color(sel.border).text_color(sel.fg).refine_style(&instance_sel)
                    })
                    .disabled(|s| {
                        s.bg(off.bg).text_color(off.fg).border_color(off.border).shadow_none().refine_style(&instance_off)
                    })
            })
            .track_focus(&focus)
            .tab_index(0)
            .tab_stop(self.tab_stop)
            .child(content);
        if let Some(name) = name {
            root = root.accessibility_label(name);
        }
        if !disabled {
            let press = self.on_press.clone();
            root = root.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                window.prevent_default();
                if let Some(press) = &press {
                    press(event, window, cx);
                }
            });
        }
        if let Some(click) = self.on_click {
            root = root.on_click(move |event, window, cx| click(event, window, cx));
        }
        if let Some(tip) = self.tooltip {
            // Follows the text drawn now even while the tip is up (a split button's caret: "More lighting builds" to
            // "Lighting bake controls").
            root = root.tooltip(crate::tooltip::live(&self.id, tip, window));
        }
        if focused {
            // The focus ring: the edge in the accent and a 3 px half-strength band just outside it.
            let ring = p.accent.hsla();
            let border = if l.bordered { px(1.) } else { px(0.) };
            let radius = self.radius.unwrap_or(Radius::Sm.px()) + px(3.);
            root = root.border_color(ring).child(
                div()
                    .flex_none()
                    .absolute()
                    .top(-(px(3.) + border))
                    .left(-(px(3.) + border))
                    .right(-(px(3.) + border))
                    .bottom(-(px(3.) + border))
                    .border(px(3.))
                    .border_color(alpha(ring, 0.5))
                    .rounded(radius),
            );
        }
        root.into_any_element()
    }
}

/// Anything the button can show as its icon.
impl From<Icon> for IconView {
    fn from(icon: Icon) -> Self {
        icon.view()
    }
}

