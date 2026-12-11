//! What sits over a 3D viewport (a native layer seen through a hole in the window, see [`crate::holes`]): the frame
//! that places it, chips, a segmented chip group, and text pills. Everything here is smoked glass (a dark translucent
//! fill under a crisp light rim, the same in every theme), so it reads over any render and floats above it, and
//! occludes, so a click on it never reaches the viewport underneath.
//!
//! Layout ([`ViewportFrame`]): chips top left and top right, a stack of pills bottom left (none cuts another), one
//! pill bottom right, a message centred (at most 420 px wide). The slots take no rows from the render.

use std::rc::Rc;

use crate::chrome_button::{ChromeButton, Colors, Size};
use gpui_kit::base::Selectable as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    Rgba, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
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

// The smoked glass. What sits over a 3D render floats over pixels no theme owns: a light theme's white chip would glare
// over a dark scene and a dark one would vanish into it. So the viewport's chips and pills are the same dark glass in
// every theme, and these literals are the one documented exception to the palette rule. The fill is dark enough that
// near-white text stays above AA over a white render (the worst case, about rgb(81, 81, 82) behind the text).

/// rgba(12, 14, 18, 0.78): the glass at rest.
const GLASS: [f32; 4] = [12., 14., 18., 0.78];
/// A notch lighter under the pointer.
const GLASS_HOVER: [f32; 4] = [28., 31., 38., 0.84];
/// A notch darker while pressed.
const GLASS_PRESSED: [f32; 4] = [8., 9., 12., 0.88];
/// The 1 px rim and the separators in a group: white at 11%.
const GLASS_RIM: [f32; 4] = [255., 255., 255., 0.11];
/// The line of light along a capsule's top inner edge: white at 9%.
const GLASS_SHEEN: [f32; 4] = [255., 255., 255., 0.09];
/// What a segment of a group takes under the pointer and pressed: a tint over the group's own glass, not a second pane
/// of it.
const SEGMENT_HOVER: [f32; 4] = [255., 255., 255., 0.08];
const SEGMENT_PRESSED: [f32; 4] = [0., 0., 0., 0.28];

fn rgba8([r, g, b, a]: [f32; 4]) -> Hsla {
    Rgba { r: r / 255., g: g / 255., b: b / 255., a }.into()
}

/// The glass's colours for this theme. Under a Windows contrast theme there is no glass: the chips take the system's
/// own surface, edge and text, as every other control does.
#[derive(Clone, Copy)]
struct Glass {
    fill: Hsla,
    hover: Hsla,
    pressed: Hsla,
    segment_hover: Hsla,
    segment_pressed: Hsla,
    rim: Hsla,
    text: Hsla,
    muted: Hsla,
    subtle: Hsla,
    off: Hsla,
    /// The accent for a chip that is on: the theme's own hue, lifted to a dark theme's lightness, because a light
    /// theme's deep accent would sink into the glass.
    accent: Hsla,
}

fn glass(cx: &App) -> Glass {
    let p = &Theme::get(cx).palette;
    if crate::theme::forced_colors(cx) {
        return Glass {
            fill: p.overlay.hsla(),
            hover: p.hover.hsla(),
            pressed: p.hover.hsla(),
            segment_hover: p.hover.hsla(),
            segment_pressed: p.hover.hsla(),
            rim: p.border.hsla(),
            text: p.fg.hsla(),
            muted: p.muted.hsla(),
            subtle: p.subtle.hsla(),
            off: p.subtle.hsla(),
            accent: p.accent.hsla(),
        };
    }
    let white = |a: f32| gpui_kit::hsla(0., 0., 1., a);
    Glass {
        fill: rgba8(GLASS),
        hover: rgba8(GLASS_HOVER),
        pressed: rgba8(GLASS_PRESSED),
        segment_hover: rgba8(SEGMENT_HOVER),
        segment_pressed: rgba8(SEGMENT_PRESSED),
        rim: rgba8(GLASS_RIM),
        text: white(0.95),
        muted: white(0.74),
        subtle: white(0.58),
        off: white(0.4),
        accent: crate::color::Oklch { l: p.accent.l.max(0.82), ..p.accent }.hsla(),
    }
}

/// What a capsule of glass wears: a 1 px specular line just under its rim's top edge, so it reads as a lit pane floating
/// over the render (offset 2 leaves 1 px showing below the 1 px rim, as in [`crate::elevation::specular`]). Nothing
/// under a contrast theme.
fn sheen(cx: &App) -> Vec<gpui_kit::BoxShadow> {
    if crate::theme::forced_colors(cx) {
        return Vec::new();
    }
    vec![gpui_kit::BoxShadow {
        color: rgba8(GLASS_SHEEN),
        offset: gpui_kit::point(px(0.), px(2.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    }]
}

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
    cover: Option<AnyElement>,
}

impl ViewportFrame {
    pub fn new(id: impl Into<ElementId>) -> Self {
        ViewportFrame { id: id.into(), body: None, top_left: Vec::new(), top_right: Vec::new(), bottom_left: Vec::new(), bottom_right: None, center: None, cover: None }
    }

    /// Something that fills the frame over the render and under everything else (a loader shown until the render has
    /// its first frame). It takes no clicks: they go to the render.
    pub fn cover(mut self, cover: impl IntoElement) -> Self {
        self.cover = Some(cover.into_any_element());
        self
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut frame = div().id(self.id).relative().size_full().min_w_0().min_h_0().overflow_hidden();
        if let Some(body) = self.body {
            frame = frame.child(div().absolute().top_0().left_0().size_full().child(body));
        }
        if let Some(cover) = self.cover {
            frame = frame.child(div().absolute().top_0().left_0().size_full().child(cover));
        }
        // The aperture: a hairline round the render's inner edge, over the render and its cover and under the chips, so
        // the picture sits in a frame instead of ending on a bright edge. It has no fill (the body may be a hole a
        // native layer shows through) and takes no pointer. Square: the native layer is a rectangle, and a rounded
        // edge would leave its corners showing outside the curve.
        frame = frame.child(div().absolute().top_0().left_0().size_full().border_1().border_color(crate::elevation::pane_rim(cx)));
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

fn chip_button(chip: &OverlayChip, cx: &App) -> ChromeButton {
    let g = glass(cx);
    let on = chip.toggled == Some(true);
    let disabled = chip.disabled.is_some();
    // A chip that is on says so in the accent (its text and its rim), and stays glass.
    let text = if disabled { g.off } else if on { g.accent } else { g.text };
    let (fill, hover, pressed) = if chip.segment { (gpui_kit::transparent_black(), g.segment_hover, g.segment_pressed) } else { (g.fill, g.hover, g.pressed) };
    let variant = Colors { color: fill, foreground: text, hover, active: pressed };
    // A segment's corners sit inside the group's rim, one pixel in, so they take the next radius down.
    let radius = if chip.segment { Radius::Xs } else { Radius::Sm };
    let mut b = ChromeButton::new(chip.id.clone()).custom(variant).with_size(Size::Small).rounded(radius.px()).bg(fill).text_color(text);
    if !chip.segment {
        b = b.border_1().border_color(if on { g.accent.opacity(0.6) } else { g.rim }).shadow(sheen(cx));
    }
    if let Some(on) = chip.toggled {
        b = b.selected(on);
    }
    b = match chip.icon {
        Some(icon) => b.icon(icon.view()).accessibility_label(chip.label.clone()),
        None => b.label(chip.label.clone()),
    };
    if chip.caret {
        b = b.dropdown_caret(true);
    }
    let tip = chip.disabled.clone().or_else(|| chip.tooltip.clone()).or_else(|| chip.icon.map(|_| chip.label.clone()));
    if let Some(tip) = tip {
        b = b.tooltip(tip);
    }
    if disabled {
        b = b.disabled(true);
    } else {
        b = b.cursor_pointer();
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
            return crate::flyout::panel(SharedString::from(format!("{:?}-flyout", self.id)), button, width, 8., content, cx)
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
        let g = glass(cx);
        // One capsule of glass: the chips are its segments, split by hairlines of the rim's own light.
        let mut row = div().id(self.id).flex().items_center().bg(g.fill).border_1().border_color(g.rim).rounded(Radius::Sm.px()).shadow(sheen(cx)).overflow_hidden();
        let n = self.chips.len();
        for (i, chip) in self.chips.into_iter().enumerate() {
            row = row.child(chip);
            if i + 1 < n {
                row = row.child(div().flex_none().w(px(1.)).h(px(14.)).bg(g.rim));
            }
        }
        if let Some(tip) = self.tooltip {
            row = row.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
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
        let g = glass(cx);
        let style = if self.mono { Text::MonoSmall } else { Text::Caption };
        let (size, line, weight, face) = style.metrics();
        // GPUI has no text shadow, so the words sit on a pane of the same glass as the chips, which keeps them legible
        // over any render.
        let color = match self.fg {
            Fg::Default | Fg::OnIntent => g.text,
            Fg::Muted => g.muted,
            Fg::Subtle => g.subtle,
        };
        let mut text = div().text_size(size).line_height(line).font_weight(weight).font_family(face.family()).text_color(color).min_w_0();
        text = if self.lines == 1 { text.truncate() } else { text.line_clamp(self.lines) };
        let body = div()
            .max_w_full()
            .px(px(7.))
            .py(px(2.))
            .bg(g.fill)
            .border_1()
            .border_color(g.rim)
            .rounded(Radius::Sm.px())
            .shadow(sheen(cx))
            .child(text.child(self.text.clone()));
        match (self.id, self.tooltip) {
            (Some(id), Some(tip)) => body
                .id(id.clone())
                .role(Role::Label)
                .aria_label(self.text)
                .test_support()
                .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
                .into_any_element(),
            _ => body.into_any_element(),
        }
    }
}

/// What a preview is doing while it loads, in a pill: a small lit dot and the words, in the mono face ("Loading…",
/// "Generating LODs…").
///
/// # Use when
/// A load has run long enough to say so: over the render it is the same glass as the chips; with nothing drawn yet
/// (`on_surface`) it is a recessed pill in the theme's own colours.
/// # Don't use when
/// The words are not a state of the load (stats, a warning count): use [`OverlayText`].
/// # Example
/// ```ignore
/// OverlayStatus::new("Generating LODs…").on_surface(!showing)
/// ```
#[derive(IntoElement)]
pub struct OverlayStatus {
    text: SharedString,
    on_surface: bool,
    glow: f32,
}

impl OverlayStatus {
    pub fn new(text: impl Into<SharedString>) -> Self {
        OverlayStatus { text: text.into(), on_surface: false, glow: 1.0 }
    }

    /// Nothing is drawn under it yet: the theme's sunken surface, edge and muted text, not the glass.
    pub fn on_surface(mut self, on: bool) -> Self {
        self.on_surface = on;
        self
    }

    /// How bright the dot is, 0 (dim) to 1 (lit): pass a slow pulse to make it breathe; lit without it.
    pub fn glow(mut self, glow: f32) -> Self {
        self.glow = glow.clamp(0.0, 1.0);
        self
    }
}

impl RenderOnce for OverlayStatus {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let g = glass(cx);
        let p = &Theme::get(cx).palette;
        let (fill, rim, words, accent) = if self.on_surface && !crate::theme::forced_colors(cx) {
            (p.sunken.hsla(), p.border.hsla(), p.muted.hsla(), p.accent.hsla())
        } else {
            (g.pressed, g.rim, g.muted, g.accent)
        };
        let (size, line, weight, face) = Text::MonoSmall.metrics();
        // The dot in a halo of its own colour: a lamp set into the pill, not a bullet.
        let dot = div()
            .flex_none()
            .size(px(10.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(accent.opacity(0.08 + 0.14 * self.glow))
            .child(div().size(px(5.)).rounded_full().bg(accent.opacity(0.55 + 0.45 * self.glow)));
        div()
            .max_w_full()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(6.))
            .pr(px(9.))
            .py(px(3.))
            .bg(fill)
            .border_1()
            .border_color(rim)
            .rounded_full()
            .child(dot)
            .child(div().min_w_0().truncate().text_size(size).line_height(line).font_weight(weight).font_family(face.family()).text_color(words).child(self.text))
    }
}

/// A stand-in for a render in the stories: bands of a scene's tones (`dark` a night interior, else a sunlit wall), so the
/// glass shows over both the render it usually floats on and the one that tests it hardest.
fn backdrop(dark: bool) -> impl IntoElement {
    let tones: [u32; 4] = if dark { [0x1b1f26, 0x2a313b, 0x101216, 0x3a2c22] } else { [0xe8eaec, 0xc9d2d9, 0xf6f1e7, 0x9aa7b1] };
    div().size_full().flex().children(tones.into_iter().map(|t| div().flex_1().h_full().bg(gpui_kit::rgb(t))))
}

/// The HUD over one backdrop: a menu chip, a group with one segment on, a toggle off and on, a disabled chip, and pills.
fn glass_frame(id: &'static str, dark: bool) -> impl IntoElement {
    div().w(px(420.)).h(px(200.)).child(
        ViewportFrame::new(id)
            .body(backdrop(dark))
            .top_left(OverlayChip::new("glass-light", "Morning").menu(vec![MenuEntry::item("Morning", |_, _| {}).checked(true)]))
            .top_right(
                OverlayGroup::new("glass-fp")
                    .chip(OverlayChip::new("glass-fp-toggle", "First person").toggled(true))
                    .chip(OverlayChip::new("glass-fp-options", "First-person options").icon(Icon::ChevronDown)),
            )
            .top_right(OverlayChip::new("glass-joints", "Joints").toggled(false))
            .top_right(OverlayChip::new("glass-pop", "Pop out").icon(Icon::Plus).disabled(Some("The preview is already out")))
            .bottom_left(OverlayText::new("authored motion  ·  vm_idle.xanim_bin  ·  12,040 tris").mono())
            .bottom_left(OverlayStatus::new("Loading…"))
            .bottom_right(OverlayText::new("3 warnings").mono()),
    )
}

/// Stories: the frame with every slot filled, and the glass over a dark and a light render.
pub fn stories() -> crate::story::Stories {
    vec![
        crate::story::Story {
            name: "viewport/material-maps",
            render: |_, _| {
                use crate::preview_parts::{ImageTile, ImageTiles};
                let tiles = vec![
                    ImageTile::new("color", "Color map", "i_fan_palm_tree_bark_01_c", "1024×512").on_click(|_, _, _| {}),
                    ImageTile::new("normal", "Normal map", "i_fan_palm_tree_bark_01_n", "Missing").disabled(true).tooltip("No source image"),
                    ImageTile::new("gloss", "Gloss map", "i_fan_palm_tree_bark_01_g", "1024×512").compact().on_click(|_, _, _| {}),
                ];
                div().w(px(420.)).child(ImageTiles::new("material-maps", tiles)).into_any_element()
            },
        },
        crate::story::Story {
            name: "viewport/glass",
            render: |_, _| {
                div().flex().flex_col().gap(px(12.)).child(glass_frame("glass-dark", true)).child(glass_frame("glass-bright", false)).into_any_element()
            },
        },
        crate::story::Story {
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
                            .cover(crate::loader_canvas::LoaderCanvas::new("story-loader", 1.4).intensity(0.5))
                            .bottom_left(OverlayStatus::new("Generating LODs…").on_surface(true).glow(0.4))
                            .bottom_left(OverlayText::new("hands viewhands_a · gun gun_view (wpn uses vm_idle)").mono().lines(2))
                            .bottom_left(OverlayText::new("authored motion  ·  vm_idle.xanim_bin  ·  12,040 tris").mono())
                            .bottom_right(OverlayText::new("3 warnings").mono())
                            .center(OverlayText::new("Set previewModel (or model) to preview this animation.").lines(3)),
                    )
                    .into_any_element()
            },
        },
    ]
}
