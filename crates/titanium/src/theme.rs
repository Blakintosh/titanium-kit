//! The six fixed themes and the colour roles components draw from.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use gpui_kit::{App, Global, Hsla};
use serde::Deserialize;

use crate::color::Oklch;

/// The fixed themes. There is no theme editor. Treyarch is graphite's steps with no hue and the original tools' orange
/// accent (Datum D-016).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeId {
    #[default]
    Graphite,
    Slate,
    Midnight,
    Treyarch,
    #[serde(rename = "treyarch-light")]
    TreyarchLight,
    Light,
}

impl ThemeId {
    pub const ALL: [ThemeId; 6] = [ThemeId::Graphite, ThemeId::Slate, ThemeId::Midnight, ThemeId::Treyarch, ThemeId::TreyarchLight, ThemeId::Light];

    pub fn name(self) -> &'static str {
        match self {
            ThemeId::Graphite => "graphite",
            ThemeId::Slate => "slate",
            ThemeId::Midnight => "midnight",
            ThemeId::Treyarch => "treyarch",
            ThemeId::TreyarchLight => "treyarch-light",
            ThemeId::Light => "light",
        }
    }

    pub fn from_name(name: &str) -> Option<ThemeId> {
        ThemeId::ALL.into_iter().find(|t| t.name() == name)
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, ThemeId::Light | ThemeId::TreyarchLight)
    }
}

/// Opt in to a shared preference. The caller validates names, resolves System, and updates its
/// own settings. Only explicit menu or palette commands should call [`publish_choice`].
pub fn share_choice(isolated: bool, cx: &mut App, apply: impl Fn(&str, &mut App) + 'static) {
    let Some(file) = winx::theme::Preference::for_user(isolated) else { return };
    let changes = file.watch();
    if let Some(name) = file.read() {
        apply(&name, cx);
    }
    cx.set_global(SharedChoice(file.clone()));
    let Ok(changes) = changes else { return };
    // The subscription lives as long as the application. No timer or per-frame file access.
    cx.spawn(async move |cx| {
        while changes.changed().await {
            if let Some(name) = file.read() {
                cx.update(|cx| apply(&name, cx));
            }
        }
    })
    .detach();
}

struct SharedChoice(winx::theme::Preference);
impl Global for SharedChoice {}

/// Store the preference itself (including System), never the palette resolved from Windows.
pub fn publish_choice(name: &str, cx: &App) -> std::io::Result<()> {
    if let Some(shared) = cx.try_global::<SharedChoice>() {
        shared.0.save(name)?;
    }
    Ok(())
}

/// One theme's palette as written in `tokens/themes.json`. Every field is required, so a theme that
/// misses a token fails to load (and fails `tests/tokens.rs`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub base: Oklch,
    pub card: Oklch,
    pub sunken: Oklch,
    pub raised: Oklch,
    pub overlay: Oklch,
    pub hover: Oklch,
    pub border: Oklch,
    pub border_strong: Oklch,
    pub fg: Oklch,
    pub muted: Oklch,
    pub subtle: Oklch,
    pub accent: Oklch,
    pub on_accent: Oklch,
    pub caution: Oklch,
    pub danger: Oklch,
    pub positive: Oklch,
    pub on_intent: Oklch,
    pub kind_a: Oklch,
    pub kind_b: Oklch,
    pub kind_c: Oklch,
    pub kind_d: Oklch,
    pub kind_e: Oklch,
    pub kind_f: Oklch,
}

/// Surfaces, back to front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Base,
    Card,
    Sunken,
    Raised,
    Overlay,
    Hover,
}

/// Text colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fg {
    #[default]
    Default,
    Muted,
    Subtle,
    /// Text on a filled intent.
    OnIntent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Border {
    Default,
    Strong,
}

/// The coloured meanings. One hue, one meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Primary action, focus, selection.
    Accent,
    /// Warnings, changed this session.
    Caution,
    /// Errors, destructive actions.
    Danger,
    /// Succeeded.
    Positive,
}

/// Six category hues, for telling an app's kinds of thing apart (Apex's asset families). Drawn only as small marks
/// (icons, micro-code badges, 6 px dots or bars) beside a name, never as body text, and carrying no status meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    A,
    B,
    C,
    D,
    E,
    F,
}

impl Palette {
    pub fn kind(&self, k: Kind) -> Oklch {
        match k {
            Kind::A => self.kind_a,
            Kind::B => self.kind_b,
            Kind::C => self.kind_c,
            Kind::D => self.kind_d,
            Kind::E => self.kind_e,
            Kind::F => self.kind_f,
        }
    }

    pub fn surface(&self, s: Surface) -> Oklch {
        match s {
            Surface::Base => self.base,
            Surface::Card => self.card,
            Surface::Sunken => self.sunken,
            Surface::Raised => self.raised,
            Surface::Overlay => self.overlay,
            Surface::Hover => self.hover,
        }
    }

    pub fn fg(&self, f: Fg) -> Oklch {
        match f {
            Fg::Default => self.fg,
            Fg::Muted => self.muted,
            Fg::Subtle => self.subtle,
            Fg::OnIntent => self.on_intent,
        }
    }

    pub fn border(&self, b: Border) -> Oklch {
        match b {
            Border::Default => self.border,
            Border::Strong => self.border_strong,
        }
    }

    pub fn intent(&self, i: Intent) -> Oklch {
        match i {
            Intent::Accent => self.accent,
            Intent::Caution => self.caution,
            Intent::Danger => self.danger,
            Intent::Positive => self.positive,
        }
    }

    /// Text drawn on a filled intent.
    pub fn on(&self, i: Intent) -> Oklch {
        match i {
            Intent::Accent => self.on_accent,
            _ => self.on_intent,
        }
    }
}

impl Palette {
    /// Every role from a Windows contrast theme's colours, so the app draws in the colours the user chose
    /// (WCAG 1.4.11 / forced colours). Surfaces are the window colour and every edge is the text colour; meaning
    /// that a theme carries in hue (changed, problems, kinds) keeps its shape and text, drawn in the text or link
    /// colour.
    pub fn from_contrast(c: &winx::accessibility::ContrastColors) -> Palette {
        let o = Oklch::from_srgb8;
        let (window, text, link) = (o(c.window), o(c.window_text), o(c.hotlight));
        Palette {
            base: window,
            card: window,
            sunken: window,
            raised: o(c.btn_face),
            overlay: window,
            hover: o(c.btn_face),
            border: text,
            border_strong: text,
            fg: text,
            muted: text,
            subtle: text,
            accent: o(c.highlight),
            on_accent: o(c.highlight_text),
            caution: link,
            danger: link,
            positive: link,
            on_intent: window,
            kind_a: text,
            kind_b: text,
            kind_c: text,
            kind_d: text,
            kind_e: text,
            kind_f: text,
        }
    }
}

/// A Windows contrast theme's palette, while the app follows one: it wins over every theme's tokens.
struct ContrastPalette(Palette);

impl Global for ContrastPalette {}

/// Whether the app is drawing in a Windows contrast theme's colours (forced colours): edges carry everything, so
/// nothing draws a shadow, a tint or a specular edge.
pub(crate) fn forced_colors(cx: &App) -> bool {
    cx.has_global::<ContrastPalette>()
}

/// Follow (`Some`) or stop following (`None`) a Windows contrast theme's colours, and redraw.
pub fn set_contrast(colors: Option<&winx::accessibility::ContrastColors>, cx: &mut App) {
    match colors {
        Some(c) => cx.set_global(ContrastPalette(Palette::from_contrast(c))),
        None => {
            if cx.has_global::<ContrastPalette>() {
                cx.remove_global::<ContrastPalette>();
            }
        }
    }
    let id = cx.try_global::<Theme>().map_or(ThemeId::default(), |t| t.id);
    Theme::set(id, cx);
}

const THEMES_JSON: &str = include_str!("../tokens/themes.json");

/// All palettes, parsed once from the embedded token file.
pub fn palettes() -> &'static BTreeMap<ThemeId, Palette> {
    static PALETTES: OnceLock<BTreeMap<ThemeId, Palette>> = OnceLock::new();
    PALETTES.get_or_init(|| match serde_json::from_str(THEMES_JSON) {
        Ok(map) => map,
        // allow: the token file is embedded at compile time and `tests/tokens.rs` parses it, so a broken
        // file can't reach a release build. Fail loudly in development.
        #[allow(clippy::panic)]
        Err(error) => panic!("invalid tokens/themes.json: {error}"),
    })
}

/// Theme tokens re-read from disk while `TITANIUM_THEMES` is set (see [`watch_tokens`]); they win over the
/// embedded ones.
struct LiveTokens(BTreeMap<ThemeId, Palette>);

impl Global for LiveTokens {}

/// Development: with `TITANIUM_THEMES=<path to tokens/themes.json>`, the theme tokens are re-read whenever that
/// file changes and every window repaints with them, no rebuild needed. A file that doesn't parse keeps the last
/// good tokens and says why on stderr. Without the variable this does nothing.
///
/// The first read happens here, before any window draws, so the first frame (and every shot of a sweep) already
/// has the file's tokens.
pub fn watch_tokens(cx: &mut App) {
    let Some(path) = std::env::var_os("TITANIUM_THEMES").map(std::path::PathBuf::from) else { return };
    let mut seen = load_tokens(&path, None, cx);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
            seen = cx.update(|cx| load_tokens(&path, seen, cx));
        }
    })
    .detach();
}

/// Applies the token file at `path` if it changed since `seen`; returns the modification time it saw.
fn load_tokens(path: &std::path::Path, seen: Option<std::time::SystemTime>, cx: &mut App) -> Option<std::time::SystemTime> {
    // allow: a development-only file watch on the token file named by TITANIUM_THEMES.
    #[allow(clippy::disallowed_methods)]
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if modified.is_none() || modified == seen {
        return seen;
    }
    #[allow(clippy::disallowed_methods)]
    let Ok(text) = std::fs::read_to_string(path) else { return modified };
    match serde_json::from_str::<BTreeMap<ThemeId, Palette>>(&text) {
        Ok(tokens) => {
            cx.set_global(LiveTokens(tokens));
            let id = Theme::get(cx).id;
            Theme::set(id, cx);
        }
        #[allow(clippy::print_stderr)]
        Err(error) => eprintln!("titanium: {} isn't valid theme tokens, keeping the last good ones: {error}", path.display()),
    }
    modified
}

/// The active theme, as a GPUI global.
#[derive(Clone, Debug)]
pub struct Theme {
    pub id: ThemeId,
    pub palette: Palette,
    /// The window draws over Mica: the base surface is painted at 90% so Mica grains it without changing its
    /// colour (BB-BOOT-06).
    pub backdrop: bool,
}

impl Global for Theme {}

impl Theme {
    pub fn get(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    /// Switches theme and redraws every window.
    /// Every `ThemeId` is in the token file (checked by `tests/tokens.rs`), so the lookup can't miss
    /// in a tested build; if it somehow does, the current theme stays.
    pub fn set(id: ThemeId, cx: &mut App) {
        let contrast = cx.try_global::<ContrastPalette>().map(|c| c.0);
        let live = cx.try_global::<LiveTokens>().and_then(|l| l.0.get(&id).copied());
        let Some(palette) = contrast.or(live).or_else(|| palettes().get(&id).copied()) else { return };
        let backdrop = cx.try_global::<Theme>().is_some_and(|t| t.backdrop);
        cx.set_global(Theme { id, palette, backdrop });
        sync_base(id, cx);
        cx.refresh_windows();
    }

    /// Whether windows draw over Mica (set once at start, before the first window opens).
    pub fn set_backdrop(backdrop: bool, cx: &mut App) {
        if let Some(theme) = cx.try_global::<Theme>().copied_theme() {
            cx.set_global(Theme { backdrop, ..theme });
            sync_base(theme.id, cx);
            cx.refresh_windows();
        }
    }

    /// A surface's colour: the base is see-through over Mica.
    pub fn surface_color(&self, surface: Surface) -> Oklch {
        let c = self.palette.surface(surface);
        if self.backdrop && surface == Surface::Base { c.with_alpha(0.9) } else { c }
    }

    pub(crate) fn hsla(c: Oklch) -> Hsla {
        c.hsla()
    }
}

/// Whether Windows is set to dark mode (for "Match Windows" before a window exists).
pub fn system_is_dark(cx: &App) -> bool {
    matches!(cx.window_appearance(), gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark)
}

/// Whether this window is drawn in dark mode; follows the Windows setting live (observe it with
/// `Window::observe_window_appearance`).
pub fn window_is_dark(window: &gpui_kit::Window) -> bool {
    matches!(window.appearance(), gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark)
}

/// The base layer paints scrollbars (and draws plots' motion) from its own theme global. These are the values it has
/// always had in Titanium's windows, the neutral ones GPUI Kit's default themes projected (Titanium's palette never
/// reached them): a grey thumb that shows on hover, Kit's neutral border and ring.
fn sync_base(id: ThemeId, cx: &mut App) {
    use gpui_kit::base::{
        PlotMotion, PlotTheme, ResizableTheme, ScrollbarEntrance, ScrollbarMode, ScrollbarMotion, ScrollbarStyles, ScrollbarTheme, Spring,
        Theme as BaseTheme, ThemeAppearance, Transition,
    };
    use gpui_kit::base::Easing;
    use gpui_kit::{hsla, px};
    use std::time::Duration;
    let dark = id.is_dark();
    let grey = |l: f32, a: f32| hsla(0., 0., l, a);
    // #525252 / #a3a3a3 at 90% for the thumb, solid under the pointer; the track is clear.
    let (thumb, thumb_hover, track) = if dark {
        (grey(0.321_568_64, 0.9), grey(0.321_568_64, 1.), grey(0.090_196_08, 0.))
    } else {
        (grey(0.639_215_7, 0.9), grey(0.639_215_7, 1.), grey(0.980_392_16, 0.))
    };
    let (fg, bg, border, ring) = if dark { (grey(0.98, 1.), grey(0.039, 1.), grey(0.149, 1.), grey(0.451, 1.)) } else { (grey(0.039, 1.), grey(1., 1.), grey(0.898, 1.), grey(0.639, 1.)) };
    let selection = if dark { hsla(0.622_994_66, 0.763_265_3, 0.480_392_16, 0.3) } else { hsla(0.591_816_37, 0.965_317_9, 0.660_784_3, 0.3) };
    let drag = if dark { grey(0.98, 0.65) } else { grey(0.09, 0.65) };
    let radius = px(6.);

    let mut tokens = gpui_kit::base::SemanticThemeTokens::default();
    tokens.colors.foreground = fg;
    tokens.colors.background = bg;
    tokens.colors.border = border;
    tokens.colors.ring = ring;
    tokens.colors.selection = selection;
    tokens.radius.md = radius;
    let fast = Duration::from_millis(120);
    let curve = |x1, y1, x2, y2| Easing::cubic_bezier(x1, y1, x2, y2).ok();
    let mut enter = Transition::new(fast);
    if let Some(e) = curve(0.16, 1.0, 0.3, 1.0) {
        enter = enter.easing(e);
    }
    let mut exit = Transition::new(fast);
    if let Some(e) = curve(0.4, 0.0, 1.0, 1.0) {
        exit = exit.easing(e);
    }
    let plot = PlotMotion::default()
        .with_pointer(Spring::new(fast).with_epsilon(0.1))
        .with_enter(enter)
        .with_exit(exit)
        .with_appear(Transition::new(Duration::from_millis(1000)).ease(|t: f32| 1. - (1. - t).powi(4)));
    let mut resizable = ResizableTheme::default();
    resizable.handle = Some(border);
    resizable.active_handle = Some(drag);
    let mut theme = BaseTheme::default();
    theme.appearance = if dark { ThemeAppearance::Dark } else { ThemeAppearance::Light };
    theme.tokens = tokens;
    theme.scrollbar = ScrollbarTheme::new()
        .with_mode(ScrollbarMode::Hover)
        .with_motion(
            ScrollbarMotion::default()
                .with_idle(Duration::from_secs(2))
                .with_enter(Duration::from_millis(300))
                .with_exit(Duration::from_millis(500))
                .with_expand(Duration::from_millis(300))
                .with_entrance(ScrollbarEntrance::Fade)
                .with_thumb_hover_entrance(ScrollbarEntrance::SlideAndFade),
        )
        .with_styles(
            ScrollbarStyles::default()
                .track(|s| s.bg(track))
                .track_hover(|s| s.bg(track))
                .track_active(|s| s.bg(track).border_color(border))
                .thumb(|s| s.bg(thumb).radius(radius))
                .thumb_hover(|s| s.bg(thumb_hover).radius(radius))
                .thumb_active(|s| s.bg(thumb_hover).radius(radius)),
        );
    theme.resizable = resizable;
    theme.plot = PlotTheme::new().with_motion(plot);
    cx.set_global(theme);
    crate::tokens::motion::sync(cx);
}

/// What every window's root draws under the app: Titanium's text face and colour on the card. A base `Root` plugin,
/// so each window gets it.
pub(crate) struct RootSurface;

impl gpui_kit::Render for RootSurface {
    fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
    }
}

impl gpui_kit::base::RootPlugin for RootSurface {
    fn prepare(&mut self, window: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) {
        window.set_rem_size(gpui_kit::px(16.));
    }

    fn style(&self, surface: &mut gpui_kit::Stateful<gpui_kit::Div>, _: &mut gpui_kit::Window, cx: &mut App) {
        use gpui_kit::{Refineable as _, Styled as _};
        let p = Theme::get(cx).palette;
        surface.style().refine(
            &gpui_kit::StyleRefinement::default()
                .font_family(crate::tokens::Text::Body.family())
                // Text with no style of its own is Body, not GPUI's 16 px default: nothing is set in a size outside
                // the scale by leaving the size out.
                .text_size(gpui_kit::px(crate::tokens::Text::Body.size_px()))
                .line_height(gpui_kit::px(crate::tokens::Text::Body.line_px()))
                // Ligatures off everywhere, so code and data read as typed (`!=`, `::`, `->` never join). Source Code
                // Pro and Public Sans barely use them, so this is a guard, not a change.
                .font_features(gpui_kit::FontFeatures::disable_ligatures())
                .bg(p.card.hsla())
                .text_color(p.fg.hsla()),
        );
    }
}

pub(crate) fn register_root(cx: &mut App) {
    gpui_kit::base::Root::register_plugin::<RootSurface>(cx, |_, _| RootSurface);
}

trait CopiedTheme {
    fn copied_theme(self) -> Option<Theme>;
}

impl CopiedTheme for Option<&Theme> {
    fn copied_theme(self) -> Option<Theme> {
        self.map(|t| Theme { id: t.id, palette: t.palette, backdrop: t.backdrop })
    }
}
