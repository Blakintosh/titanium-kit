//! Every theme defines every token, and every pairing a component draws passes its contrast floors.
//! Floors from docs/titanium.md. APCA: body 75, muted 60, subtle 38, intents and text on intents 60. WCAG 2: every ink
//! at 4.5:1 on the surfaces text sits on (4:1 on a hovered row), body text at 7:1.

use titanium::color::{Oklch, apca};
use titanium::theme::{Fg, Intent, Kind, Surface, ThemeId, palettes};

const TEXT_SURFACES: [Surface; 5] = [Surface::Base, Surface::Card, Surface::Sunken, Surface::Raised, Surface::Overlay];

#[test]
fn every_theme_is_defined() {
    for id in ThemeId::ALL {
        assert!(palettes().contains_key(&id), "tokens/themes.json is missing {}", id.name());
    }
}

#[test]
fn text_meets_its_contrast_floor_in_every_theme() {
    let mut failures = Vec::new();
    for (id, p) in palettes() {
        for surface in TEXT_SURFACES {
            for (fg, floor) in [(Fg::Default, 75.0), (Fg::Muted, 60.0), (Fg::Subtle, 38.0)] {
                let lc = apca(p.fg(fg), p.surface(surface)).abs();
                if lc < floor {
                    failures.push(format!("{}: {fg:?} on {surface:?} is Lc {lc:.1}, needs {floor}", id.name()));
                }
            }
            for intent in [Intent::Accent, Intent::Caution, Intent::Danger, Intent::Positive] {
                let lc = apca(p.intent(intent), p.surface(surface)).abs();
                if lc < 60.0 {
                    failures.push(format!("{}: {intent:?} text on {surface:?} is Lc {lc:.1}, needs 60", id.name()));
                }
            }
        }
        for intent in [Intent::Accent, Intent::Danger] {
            let lc = apca(p.on(intent), p.intent(intent)).abs();
            if lc < 60.0 {
                failures.push(format!("{}: text on filled {intent:?} is Lc {lc:.1}, needs 60", id.name()));
            }
        }
    }
    assert!(failures.is_empty(), "contrast failures:\n{}", failures.join("\n"));
}

/// The kind hues are drawn as small dots on the card, the sunken wells (lists, tab strips) and the raised inputs,
/// so each must stand clear of them (Lc 45, the floor for non-text marks), and no two may blur into one another.
#[test]
fn kind_dots_stand_clear_of_surfaces_and_each_other() {
    let mut failures = Vec::new();
    for (id, p) in palettes() {
        for surface in [Surface::Base, Surface::Card, Surface::Sunken, Surface::Raised, Surface::Overlay] {
            for kind in [Kind::A, Kind::B, Kind::C, Kind::D, Kind::E, Kind::F] {
                let lc = apca(p.kind(kind), p.surface(surface)).abs();
                if lc < 45.0 {
                    failures.push(format!("{}: {kind:?} on {surface:?} is Lc {lc:.1}, needs 45", id.name()));
                }
            }
        }
        let kinds = [Kind::A, Kind::B, Kind::C, Kind::D, Kind::E, Kind::F];
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                let (x, y) = (p.kind(*a), p.kind(*b));
                let gap = (((x.h - y.h + 540.0) % 360.0) - 180.0).abs();
                if gap < 40.0 {
                    failures.push(format!("{}: {a:?} and {b:?} are only {gap:.0} degrees of hue apart", id.name()));
                }
            }
        }
    }
    assert!(failures.is_empty(), "kind failures:
{}", failures.join("
"));
}

/// WCAG 2 relative luminance of a token (gamma-decoded sRGB).
fn luminance(c: Oklch) -> f32 {
    let [r, g, b] = c.srgb().map(|v| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG 2 contrast ratio.
fn ratio(a: Oklch, b: Oklch) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// WCAG AA beside the APCA floors: APCA barely moves with how dark a dark surface is and WCAG 2 does, so the pair holds
/// the inks from both sides. Every ink reads at 4.5:1 on every surface text sits on and at 4:1 on a hovered row; body
/// text reads at 7:1; an accent button's label reads on it.
#[test]
fn every_ink_meets_wcag_aa_on_every_text_surface() {
    let mut failures = Vec::new();
    for (id, p) in palettes() {
        let surfaces = TEXT_SURFACES.map(|s| (s, 4.5)).into_iter().chain([(Surface::Hover, 4.0)]);
        for (surface, floor) in surfaces {
            let ground = p.surface(surface);
            for (name, ink) in [("subtle", p.subtle), ("muted", p.muted), ("accent", p.accent), ("danger", p.danger)] {
                let r = ratio(ink, ground);
                if r < floor {
                    failures.push(format!("{}: {name} on {surface:?} is {r:.2}:1, needs {floor}", id.name()));
                }
            }
            let r = ratio(p.fg, ground);
            if r < 7.0 {
                failures.push(format!("{}: text on {surface:?} is {r:.2}:1, needs 7", id.name()));
            }
        }
        let r = ratio(p.on_accent, p.accent);
        if r < 4.5 {
            failures.push(format!("{}: text on the accent is {r:.2}:1, needs 4.5", id.name()));
        }
    }
    assert!(failures.is_empty(), "WCAG failures:\n{}", failures.join("\n"));
}

/// The surfaces keep their order, so depth reads the same in every theme: a well is recessed below the card it sits in,
/// the card stands off the window, and a raised control stands off the card. A hovered row is the lightest surface in a
/// dark theme and presses in (darker than the window) in Light. The dark themes anchor deep, keep their text near
/// white and hold three distinct text steps.
#[test]
fn surfaces_step_in_order_and_dark_themes_anchor_deep() {
    for (id, p) in palettes() {
        let name = id.name();
        assert!(p.sunken.l < p.card.l, "{name}: a well is recessed below the card");
        assert!(p.card.l > p.base.l, "{name}: the card stands off the window");
        assert!(p.raised.l > p.card.l, "{name}: a raised control stands off the card");
        if id.is_dark() {
            assert!(p.hover.l > p.raised.l, "{name}: hover is the lightest surface");
            assert!(p.base.l < 0.3 && p.fg.l > 0.85, "{name}: a dark theme");
            assert!(p.fg.l - p.muted.l >= 0.08 && p.muted.l - p.subtle.l >= 0.06, "{name}: three distinct text steps");
        } else {
            assert!(p.hover.l < p.base.l, "{name}: hover presses in");
            assert!(p.base.l > 0.9 && p.fg.l < 0.35, "{name}: a light theme");
            assert!(p.card.l - p.base.l >= 0.03, "{name}: paper stands off the chrome");
        }
    }
}

