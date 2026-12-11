//! Elevation: the floating plane. Docked panes are square and meet at hairlines; what floats over them (a menu, a
//! popover, a flyout, a tooltip, a dialog, the palette) is rounded, wears a crisp 1 px rim and casts a real shadow, so
//! it reads as lifted off the bench in every theme.
//!
//! One place owns the recipe, so every floating surface is the same surface:
//!
//! - [`Elevate::elevated`] dresses a surface for its [`Elevation`]: the overlay fill, the rim, the plane's corner
//!   radius and its shadow stack (with the top specular edge in dark themes).
//! - [`shadows`] and [`shadows_at`] are the stack alone, for a surface that draws its own fill or fades its shadow in.
//! - [`rim`], [`scrim`] and [`control`] are the parts.
//!
//! A dark theme can't show a 10% black shadow: on a surface at 16% lightness it is invisible. So dark shadows are deep
//! (two layers, a wide ambient one and a tight contact one) and the surface gets a lighter rim plus a 1 px specular
//! line along its top inner edge, which is what separates it from the pane behind. Light themes keep soft, tuned
//! shadows and a dark hairline rim. Under a Windows contrast theme there are no shadows and no specular edge: the rim is
//! the system's own edge colour.

use gpui_kit::{App, BoxShadow, Hsla, Styled, hsla, point, px};

use crate::theme::{self, Theme};
use crate::tokens::Radius;

/// How far off the bench a surface sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Elevation {
    /// Menus, popovers, drop-downs, flyouts, tooltips, banners: `Radius::Md`.
    Popover,
    /// Dialogs and the palette: `Radius::Lg`.
    Modal,
}

impl Elevation {
    /// The corner radius of this plane.
    pub(crate) fn radius(self) -> Radius {
        match self {
            Elevation::Popover => Radius::Md,
            Elevation::Modal => Radius::Lg,
        }
    }
}

/// How a theme lights its floating plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Light {
    Dark,
    Light,
    /// A Windows contrast theme: edges only.
    Forced,
}

fn light(cx: &App) -> Light {
    if theme::forced_colors(cx) {
        Light::Forced
    } else if Theme::get(cx).id.is_dark() {
        Light::Dark
    } else {
        Light::Light
    }
}

fn black(alpha: f32) -> Hsla {
    hsla(0., 0., 0., alpha)
}

fn white(alpha: f32) -> Hsla {
    hsla(0., 0., 1., alpha)
}

fn drop(y: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(spread), inset: false }
}

/// The 1 px line of light along a surface's top inner edge, just under its 1 px border. `None` where a theme has no
/// specular edge (light themes, contrast themes).
pub(crate) fn specular(cx: &App) -> Option<BoxShadow> {
    // Painted over the fill and under the border, so the line starts one pixel in: offset 2 leaves 1 px showing below a
    // 1 px border, and it follows the surface's corner radius.
    (light(cx) == Light::Dark).then(|| BoxShadow {
        color: white(0.06),
        offset: point(px(0.), px(2.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    })
}

/// The shadow stack of a floating surface at full strength.
pub(crate) fn shadows(level: Elevation, cx: &App) -> Vec<BoxShadow> {
    shadows_at(level, 1., cx)
}

/// The shadow stack at `strength` 0..1, for a surface whose shadow fades in as it opens.
pub(crate) fn shadows_at(level: Elevation, strength: f32, cx: &App) -> Vec<BoxShadow> {
    let k = strength.clamp(0., 1.);
    let mut stack = match (light(cx), level) {
        (Light::Forced, _) => Vec::new(),
        (Light::Dark, Elevation::Modal) => vec![drop(24., 64., 0., black(0.58 * k)), drop(4., 16., 0., black(0.36 * k))],
        (Light::Dark, Elevation::Popover) => vec![drop(12., 32., 0., black(0.50 * k)), drop(2., 8., 0., black(0.32 * k))],
        (Light::Light, Elevation::Modal) => vec![drop(24., 56., -8., black(0.18 * k)), drop(4., 14., 0., black(0.08 * k))],
        (Light::Light, Elevation::Popover) => vec![drop(10., 28., -4., black(0.14 * k)), drop(2., 6., 0., black(0.06 * k))],
    };
    if let Some(edge) = specular(cx) {
        stack.push(BoxShadow { color: edge.color.opacity(k), ..edge });
    }
    stack
}

/// The 1 px rim of a floating surface: a lighter edge in dark themes, a dark hairline in light ones, the system's edge
/// colour under a contrast theme. Translucent, so it sits on the surface's own fill.
pub(crate) fn rim(cx: &App) -> Hsla {
    match light(cx) {
        Light::Dark => white(0.11),
        Light::Light => black(0.13),
        Light::Forced => Theme::get(cx).palette.border.hsla(),
    }
}

/// The scrim over what is behind a dialog or the palette.
pub(crate) fn scrim(cx: &App) -> Hsla {
    match light(cx) {
        Light::Dark => black(0.45),
        Light::Light => black(0.12),
        Light::Forced => black(0.5),
    }
}

/// What a raised control (a secondary button, a chip) wears so it reads as pressable: the top specular edge plus a
/// tight contact shadow in dark themes, a 1 px contact shadow in light ones. Empty under a contrast theme.
pub(crate) fn control(cx: &App) -> Vec<BoxShadow> {
    match light(cx) {
        Light::Dark => {
            let mut stack = vec![drop(1., 2., 0., black(0.30))];
            if let Some(edge) = specular(cx) {
                stack.push(edge);
            }
            stack
        }
        Light::Light => vec![drop(1., 2., 0., black(0.06))],
        Light::Forced => Vec::new(),
    }
}

/// The gossamer 1 px rim of a framed workspace pane or inset card: translucent white in dark themes so it sits over
/// any surface without feeling heavy, soft dark hairline in light themes, system edge under forced colours.
pub(crate) fn pane_rim(cx: &App) -> Hsla {
    match light(cx) {
        Light::Dark => white(0.075),
        Light::Light => black(0.09),
        Light::Forced => Theme::get(cx).palette.border.hsla(),
    }
}

/// Delicate top inner catchlight on a framed workspace pane or inspector card in dark themes, and a whisper contact
/// lift in light themes. Empty under forced colours.
pub(crate) fn pane_sheen(cx: &App) -> Vec<BoxShadow> {
    match light(cx) {
        Light::Dark => vec![BoxShadow {
            color: white(0.055),
            offset: point(px(0.), px(2.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        }],
        Light::Light => vec![drop(1., 3., 0., black(0.045))],
        Light::Forced => Vec::new(),
    }
}

/// Optical depth for a recessed well (`Surface::Sunken`: text inputs, search fields, segmented trays, sliders): a dark
/// top inner shadow and faint bottom catchlight in dark themes so the control feels milled into the surface.
pub(crate) fn recessed(cx: &App) -> Vec<BoxShadow> {
    match light(cx) {
        Light::Dark => vec![
            BoxShadow {
                color: black(0.36),
                offset: point(px(0.), px(1.5)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: true,
            },
            BoxShadow {
                color: white(0.035),
                offset: point(px(0.), px(-1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
        ],
        Light::Light => vec![BoxShadow {
            color: black(0.06),
            offset: point(px(0.), px(1.5)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: true,
        }],
        Light::Forced => Vec::new(),
    }
}

/// Physical keycap depth for `Kbd`: top inner specular edge plus a crisp 1 px bottom lip.
pub(crate) fn keycap(cx: &App) -> Vec<BoxShadow> {
    match light(cx) {
        Light::Dark => vec![
            drop(1., 0., 0., black(0.45)),
            BoxShadow {
                color: white(0.08),
                offset: point(px(0.), px(2.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
        ],
        Light::Light => vec![drop(1., 0., 0., Theme::get(cx).palette.border_strong.hsla())],
        Light::Forced => Vec::new(),
    }
}

/// Dressing a surface for the floating plane.
pub(crate) trait Elevate: Styled + Sized {
    /// The whole recipe: the overlay fill, the 1 px rim, the plane's corner radius and its shadow stack. The surface's
    /// own children must keep clear of the rounded corners (GPUI clips to the rectangle, not the radius): pad the
    /// surface, or round the first and last child to match.
    fn elevated(self, level: Elevation, cx: &App) -> Self {
        let p = Theme::get(cx).palette;
        self.bg(p.overlay.hsla()).border_1().border_color(rim(cx)).rounded(level.radius().px()).shadow(shadows(level, cx))
    }
}

impl<T: Styled + Sized> Elevate for T {}
