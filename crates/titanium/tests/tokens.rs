//! Every theme defines every token, and every pairing a component draws passes its APCA floor.
//! Floors from docs/rust/titanium.md: body 75, muted 60, subtle 45, intents and text on intents 60.

use titanium::color::apca;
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
            for (fg, floor) in [(Fg::Default, 75.0), (Fg::Muted, 60.0), (Fg::Subtle, 45.0)] {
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
            for kind in [Kind::A, Kind::B, Kind::C, Kind::D] {
                let lc = apca(p.kind(kind), p.surface(surface)).abs();
                if lc < 45.0 {
                    failures.push(format!("{}: {kind:?} on {surface:?} is Lc {lc:.1}, needs 45", id.name()));
                }
            }
        }
        let kinds = [Kind::A, Kind::B, Kind::C, Kind::D];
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
