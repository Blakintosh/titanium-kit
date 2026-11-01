//! The 125,000-row story: Titanium's `DataGrid` over as many asset rows as a full BO3 asset index has, so its
//! virtualisation is measured at that size (it was GPUI Kit's DataTable before Titanium owned its grid).

use std::sync::OnceLock;

use gpui_kit::SharedString;

use crate::primitives::text;
use crate::theme::Fg;
use crate::tokens::Text;

pub const SPIKE_ROWS: usize = 125_000;

struct AssetRow {
    name: SharedString,
    kind: &'static str,
    gdt: SharedString,
    modified: SharedString,
}

/// Deterministic rows that look like a real asset index: `zm_castle_banner_c_04217`, `xmodel`, `zm_castle.gdt`.
fn rows() -> &'static [AssetRow] {
    static ROWS: OnceLock<Vec<AssetRow>> = OnceLock::new();
    ROWS.get_or_init(|| {
        const PREFIX: [&str; 6] = ["zm", "mp", "cp", "wpn", "fx", "p7"];
        const WORDS: [&str; 12] =
            ["castle", "banner", "bell", "torch", "crate", "door", "ray_gun", "lantern", "barrier", "statue", "gate", "pillar"];
        const KINDS: [&str; 8] = ["xmodel", "material", "image", "sound", "weapon", "fx", "xanim", "localize"];
        const GDTS: [&str; 5] = ["zm_castle.gdt", "zm_castle_props.gdt", "weapons_zm.gdt", "fx_castle.gdt", "sounds_zm.gdt"];
        (0..SPIKE_ROWS)
            .map(|i| AssetRow {
                name: format!("{}_{}_{}_{:05}", PREFIX[i % 6], WORDS[(i / 6) % 12], WORDS[(i / 72) % 12], i).into(),
                kind: KINDS[(i * 7) % 8],
                gdt: GDTS[(i * 3) % 5].into(),
                modified: format!("2026-{:02}-{:02}", 1 + (i % 12), 1 + (i % 28)).into(),
            })
            .collect()
    })
}

pub fn stories() -> crate::story::Stories {
    use crate::primitives::panel;
    use crate::story::Story;
    use crate::theme::Surface;
    use gpui_kit::IntoElement as _;

    vec![Story {
        name: "table/assets-125k",
        render: |window, cx| {
            use crate::grid::{DataGrid, GridState};
            let state = window.use_keyed_state("assets-125k", cx, |_, _| GridState::new()).read(cx).clone();
            const COLUMNS: [&str; 3] = ["Type", "GDT", "Modified"];
            panel(Surface::Card)
                .id("assets")
                .fill()
                .child(
                    DataGrid::new("assets-grid", "Assets", &state, SPIKE_ROWS, 360., vec![110., 200., 120.])
                        .lead_header(text(Text::BodyStrong, "Asset"))
                        .header(|c, _, _| text(Text::BodyStrong, COLUMNS[c]).into_any_element())
                        .lead(|r, _, _| match rows().get(r) {
                            Some(row) => text(Text::Mono, row.name.clone()).truncate().into_any_element(),
                            None => text(Text::Body, "").into_any_element(),
                        })
                        .cell(|r, c, _, _| {
                            let Some(row) = rows().get(r) else { return text(Text::Body, "").into_any_element() };
                            match c {
                                0 => text(Text::Body, row.kind).fg(Fg::Muted).into_any_element(),
                                1 => text(Text::Mono, row.gdt.clone()).fg(Fg::Muted).truncate().into_any_element(),
                                _ => text(Text::Mono, row.modified.clone()).fg(Fg::Subtle).into_any_element(),
                            }
                        }),
                )
                .into_any_element()
        },
    }]
}
