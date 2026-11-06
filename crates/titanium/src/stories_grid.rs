//! Stories for the grids: `DataGrid` (a 400-row table with a ticked row and a mixed select-all) and `RecordTable`
//! (rows with a problem, marked rows, an empty table and a full one).

use gpui_kit::{Context, Entity, IntoElement, Render, SharedString, Window};

use crate::controls::Checkbox;
use crate::grid::{CellFill, DataGrid, GridState};
use crate::hscroll::HScroll;
use crate::primitives::{panel, text, vstack};
use crate::props::{RecordColumn, RecordRow, RecordTable};
use crate::story::{Stories, Story};
use crate::theme::{Fg, Surface};
use crate::tokens::{Space, Text};

const PROPERTIES: [(&str, f32); 12] = [
    ("Damage", 150.),
    ("Clip size", 150.),
    ("Fire type", 168.),
    ("ADS", 104.),
    ("View model", 232.),
    ("World model", 232.),
    ("Fire sound", 232.),
    ("Reload time", 150.),
    ("Range", 150.),
    ("Class", 168.),
    ("Penetrates", 104.),
    ("Description", 232.),
];

struct GridModel {
    state: GridState,
}

impl Render for GridModel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let widths: Vec<f32> = PROPERTIES.iter().map(|p| p.1).collect();
        panel(Surface::Card).fill().child(
            DataGrid::new("assets", "Assets", &self.state, 400, 250., widths)
                .lead_header(Checkbox::new("all", "Select all rows", false).mixed().label_hidden().on_toggle(|_, _, _| {}))
                .header(|c, _, _| {
                    vstack()
                        .child(text(Text::BodyStrong, PROPERTIES[c].0).truncate())
                        .child(text(Text::MonoSmall, PROPERTIES[c].0.to_lowercase().replace(' ', "_")).fg(Fg::Subtle).truncate())
                        .into_any_element()
                })
                .lead(|r, _, _| text(Text::Mono, format!("ar_standard_{r:03}")).truncate().into_any_element())
                .cell(|r, c, _, _| text(Text::Mono, format!("{}", (r * 7 + c * 13) % 97)).truncate().into_any_element())
                .cell_fills(|r, c, _| {
                    (c == 3 && r % 3 != 2).then(|| {
                        let (red, green, blue) = (((r * 37) % 256) as u8, ((r * 91 + 40) % 256) as u8, ((r * 53 + 120) % 256) as u8);
                        let light = u32::from(red) + u32::from(green) + u32::from(blue) > 380;
                        let ink = if light { 0 } else { 255 };
                        CellFill::rgb(red, green, blue).text(format!("{red} {green} {blue}")).text_rgb(ink, ink, ink)
                    })
                })
                .selected(|r| r == 2),
        )
    }
}

struct RecordModel {
    scroll: HScroll,
    rows: usize,
    full: bool,
}

impl Render for RecordModel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let titles = ["Purpose", "Side", "Pitch", "Yaw", "Roll", "Duration", "Delay", "Slot"];
        let columns: Vec<RecordColumn> = titles
            .iter()
            .map(|t| RecordColumn { title: SharedString::from(*t), tip: SharedString::from(format!("{t}: stored as a field.")), width: 96. })
            .collect();
        let rows = (0..self.rows)
            .map(|r| RecordRow {
                cells: titles.iter().map(|t| text(Text::Mono, format!("{}{r}", &t[..1])).into_any_element()).collect(),
                problem: (r == 1).then(|| SharedString::from("Pitch: 1.5 isn't a whole number.")),
                marked: r == 2 || r == 3,
                active: r == 0,
                inherited: false,
            })
            .collect();
        let add = if self.full { Err("Kick patterns holds up to 4 rows".into()) } else { Ok("Add a row".into()) };
        vstack().pad(Space::S4).child(
            RecordTable::new("kicks", "Kick patterns", &self.scroll, columns, rows)
                .empty("No rows. Add row adds the first.")
                .add_tip(add),
        )
    }
}

fn record(window: &mut Window, cx: &mut gpui_kit::App, key: &'static str, rows: usize, full: bool) -> Entity<RecordModel> {
    window.use_keyed_state(key, cx, move |_, _| RecordModel { scroll: HScroll::new(), rows, full })
}

pub fn stories() -> Stories {
    vec![
        Story {
            name: "grid/assets-400",
            render: |window, cx| {
                let model = window.use_keyed_state("grid-400", cx, |_, _| GridModel { state: GridState::new() });
                model.into_any_element()
            },
        },
        Story {
            name: "record-table/rows",
            render: |window, cx| record(window, cx, "rt-rows", 4, true).into_any_element(),
        },
        Story {
            name: "record-table/empty",
            render: |window, cx| record(window, cx, "rt-empty", 0, false).into_any_element(),
        },
    ]
}
