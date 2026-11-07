//! Stories for the asset editor's property editing: the row and every value editor, wired to a small model that
//! applies their events the way an app does, with the last event shown so Chase can check it.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Role, SharedString, Styled as _, Task, Window};
use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _, TestSupportExt as _};

use crate::primitives::{hstack, text, vstack};
use crate::props::{
    CollapsibleHeader, FormSubheading, RailItem, SectionHeading,
    ChoiceEvent, ChoiceField, ChoiceOption, ColorEvent, ColorSwatch, LineItem, LineListEditor, LineListEvent, PropertyRow,
    RefEvent, RefField, RefQuery, RefSource, RefSuggestion, ScrubEvent, ScrubNumber,
};
use crate::story::{Stories, Story};
use crate::theme::{Fg, Kind};
use crate::tokens::{Space, Text, Width};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    Rows,
    Numbers,
    Choice,
    Reference,
    Colour,
    Lines,
    Sections,
}

const MODELS: [(&str, &str); 14] = [
    ("p7_zm_der_banner", "zm_castle.gdt"),
    ("p7_zm_der_banner_torn", "zm_castle.gdt"),
    ("p7_zm_der_barrel", "zm_props.gdt"),
    ("p7_zm_der_crate_01", "zm_props.gdt"),
    ("p7_zm_der_crate_02", "zm_props.gdt"),
    ("p7_zm_der_door_wood", "zm_castle.gdt"),
    ("p7_zm_der_lamp_hanging", "zm_lights.gdt"),
    ("p7_zm_der_lamp_wall", "zm_lights.gdt"),
    ("p7_zm_der_pillar", "zm_castle.gdt"),
    ("p7_zm_der_rubble_pile", "zm_props.gdt"),
    ("p7_zm_der_stairs", "zm_castle.gdt"),
    ("p7_zm_der_table", "zm_props.gdt"),
    ("p7_zm_der_torch", "zm_lights.gdt"),
    ("p7_zm_der_window_frame_a_very_long_name_that_trims", "zm_castle_architecture_pieces.gdt"),
];

/// The index the reference fields ask: exact first, then starts-with, then contains; ties shorter, then by name.
fn suggest(query: &RefQuery) -> Vec<RefSuggestion> {
    let all = MODELS.iter().map(|(n, d)| RefSuggestion::new(*n, *d));
    match query {
        RefQuery::All => all.collect(),
        RefQuery::Typed(text) => {
            let key = text.to_lowercase();
            let mut ranked: Vec<(u8, RefSuggestion)> = all
                .filter_map(|s| {
                    let name = s.name.to_lowercase();
                    let rank = if name == key { 0 } else if name.starts_with(&key) { 1 } else if name.contains(&key) { 2 } else { return None };
                    Some((rank, s))
                })
                .collect();
            ranked.sort_by(|(ra, a), (rb, b)| ra.cmp(rb).then(a.name.len().cmp(&b.name.len())).then(a.name.cmp(&b.name)));
            ranked.into_iter().map(|(_, s)| s).take(50).collect()
        }
    }
}

/// The app's half of a number field: step in decimal and print without trailing zeros.
fn stepped(value: &str, steps: f64, step: f64) -> SharedString {
    let v = value.replace(',', "").parse::<f64>().unwrap_or(0.);
    let next = ((v + steps * step) * 1e6).round() / 1e6;
    let text = format!("{next:.6}");
    SharedString::from(text.trim_end_matches('0').trim_end_matches('.').to_string())
}

struct PropsDemo {
    show: Show,
    last: SharedString,
    damage: Entity<ScrubNumber>,
    damage_was: Option<SharedString>,
    spread: Entity<ScrubNumber>,
    narrow: Entity<ScrubNumber>,
    locked: Entity<ScrubNumber>,
    class: Entity<ChoiceField>,
    model: Entity<RefField>,
    slow_model: Entity<RefField>,
    tint: Entity<ColorSwatch>,
    glow: Entity<ColorSwatch>,
    tags: Entity<LineListEditor>,
    overrides: Entity<LineListEditor>,
    bones: Entity<LineListEditor>,
    selected: usize,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

impl PropsDemo {
    fn new(show: Show, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let number = |label: &str, value: &str, step: f64, window: &mut Window, cx: &mut Context<Self>| {
            let label = SharedString::from(label.to_string());
            let field = cx.new(|cx| ScrubNumber::new(label.clone(), value.to_string(), window, cx));
            let subscription = cx.subscribe_in(&field, window, move |this: &mut Self, field, event: &ScrubEvent, window, cx| {
                let value = field.read(cx).value().clone();
                let next = match event {
                    ScrubEvent::Step { steps, continuous } => {
                        this.last = format!("{label}: step {steps} ({})", if *continuous { "continuous" } else { "single" }).into();
                        stepped(&value, *steps, step)
                    }
                    ScrubEvent::Commit(text) => {
                        this.last = format!("{label}: commit {text}").into();
                        text.clone()
                    }
                    ScrubEvent::Cancel => {
                        this.last = format!("{label}: cancel").into();
                        value.clone()
                    }
                };
                if label.as_ref() == "Damage" && this.damage_was.is_none() && next != value {
                    this.damage_was = Some(value);
                }
                field.update(cx, |f, cx| f.set_value(next, window, cx));
                cx.notify();
            });
            (field, subscription)
        };
        let mut subscriptions = Vec::new();
        let mut field = |label: &str, value: &str, step: f64, window: &mut Window, cx: &mut Context<Self>| {
            let (field, subscription) = number(label, value, step, window, cx);
            subscriptions.push(subscription);
            field
        };
        let damage = field("Damage", "10", 1., window, cx);
        let spread = field("Spread", "0.25", 0.01, window, cx);
        let narrow = field("Count", "3", 1., window, cx);
        let locked = field("Fire time", "0.1", 0.01, window, cx);
        locked.update(cx, |f, cx| f.set_disabled(Some("Disabled by this type's deffile: only for burst weapons".into()), window, cx));
        narrow.update(cx, |f, cx| {
            f.set_integer(true);
            f.set_bounds(Some(0.), Some(10.), cx);
        });
        spread.update(cx, |f, cx| f.set_bounds(Some(0.), Some(1.), cx));
        spread.update(cx, |f, cx| f.set_range(Some("Range 0 – 1".into()), cx));

        let options = vec![
            ChoiceOption::labelled("pistol", "Pistol"),
            ChoiceOption::labelled("rifle", "Rifle"),
            ChoiceOption::labelled("rocketlauncher", "Rocket launcher"),
            ChoiceOption::labelled("shotgun", "Shotgun"),
            ChoiceOption::labelled("smg", "SMG"),
            ChoiceOption::labelled("spread", "Spread"),
            ChoiceOption::labelled("grenade", "Grenade"),
            ChoiceOption::labelled("mg", "Machine gun"),
            ChoiceOption::labelled("sniper", "Sniper"),
            ChoiceOption::labelled("melee", "Melee"),
            ChoiceOption::labelled("beam", "Beam"),
            ChoiceOption::labelled("turret", "Turret"),
        ];
        let class = cx.new(|cx| ChoiceField::new("Weapon class", options, Some(1), window, cx));
        subscriptions.push(cx.subscribe_in(&class, window, |this: &mut Self, _, ChoiceEvent::Pick(i), _, cx| {
            this.last = format!("Weapon class: pick {i}").into();
            cx.notify();
        }));

        let (model, slow_model) = Self::references(&mut subscriptions, window, cx);
        let (tint, glow) = Self::colours(&mut subscriptions, window, cx);
        let (tags, overrides) = Self::lists(&mut subscriptions, window, cx);
        let bones = cx.new(|cx| LineListEditor::lines("Bone Stabilizers", "Add a bone", Vec::new(), window, cx));
        PropsDemo {
            show,
            bones,
            last: "No edits yet".into(),
            damage,
            damage_was: None,
            spread,
            narrow,
            locked,
            class,
            model,
            slow_model,
            tint,
            glow,
            tags,
            overrides,
            selected: 1,
            _subscriptions: subscriptions,
        }
    }

    fn references(subscriptions: &mut Vec<gpui_kit::Subscription>, window: &mut Window, cx: &mut Context<Self>) -> (Entity<RefField>, Entity<RefField>) {
        let source: RefSource = Rc::new(|query, _, _| Task::ready(suggest(&query)));
        let model = cx.new(|cx| RefField::new("World model", Kind::A, "xmodel", "p7_zm_der_barrel", source, window, cx));
        model.update(cx, |f, cx| f.set_can_follow(true, cx));
        // An index still loading: answers after 600 ms, so "Loading…" shows first.
        let slow: RefSource = Rc::new(|query, _, cx| {
            let timer = cx.background_executor().timer(Duration::from_millis(600));
            cx.background_executor().spawn(async move {
                timer.await;
                suggest(&query)
            })
        });
        let slow_model = cx.new(|cx| RefField::new("View model", Kind::B, "xmodel", "", slow, window, cx));
        for field in [&model, &slow_model] {
            subscriptions.push(cx.subscribe_in(field, window, |this: &mut Self, field, event: &RefEvent, window, cx| {
                this.last = match event {
                    RefEvent::Commit(name) => format!("commit {name}").into(),
                    RefEvent::Follow(name) => format!("follow {name}").into(),
                };
                if let RefEvent::Commit(name) = event {
                    let known = MODELS.iter().any(|(n, _)| *n == name.as_ref());
                    field.update(cx, |f, cx| {
                        f.set_value(name.clone(), window, cx);
                        f.set_can_follow(known, cx);
                    });
                }
                cx.notify();
            }));
        }
        (model, slow_model)
    }

    fn colours(subscriptions: &mut Vec<gpui_kit::Subscription>, window: &mut Window, cx: &mut Context<Self>) -> (Entity<ColorSwatch>, Entity<ColorSwatch>) {
        let tint = cx.new(|cx| ColorSwatch::new("Tint", [0.039, 0.149, 0.706, 0.5], true, window, cx));
        let glow = cx.new(|cx| ColorSwatch::new("Glow", [1., 0.5, 0., 1.], false, window, cx));
        for swatch in [&tint, &glow] {
            subscriptions.push(cx.subscribe_in(swatch, window, |this: &mut Self, swatch, ColorEvent::Change { rgba, continuous }, window, cx| {
                this.last = format!(
                    "colour {:.3} {:.3} {:.3} {:.3} ({})",
                    rgba[0],
                    rgba[1],
                    rgba[2],
                    rgba[3],
                    if *continuous { "continuous" } else { "single" }
                )
                .into();
                let rgba = *rgba;
                swatch.update(cx, |s, cx| s.set_rgba(rgba, window, cx));
                cx.notify();
            }));
        }
        (tint, glow)
    }

    fn lists(subscriptions: &mut Vec<gpui_kit::Subscription>, window: &mut Window, cx: &mut Context<Self>) -> (Entity<LineListEditor>, Entity<LineListEditor>) {
        let tags = cx.new(|cx| {
            let items = ["tag_clip", "tag_sight_on", "tag_flash"].into_iter().map(LineItem::line).collect();
            let mut list = LineListEditor::lines("Hide tags", "Add a tag", items, window, cx);
            list.set_max_rows(5, cx);
            list
        });
        let overrides = cx.new(|cx| {
            let items = vec![LineItem::pair("mtl_banner_red", "mtl_banner_blue"), LineItem::pair("mtl_rope", "nodraw")];
            LineListEditor::pairs(
                "Skin overrides",
                ["Surface material".into(), "Override".into()],
                ["Surface material".into(), "Replacement".into()],
                items,
                window,
                cx,
            )
        });
        for list in [&tags, &overrides] {
            subscriptions.push(cx.subscribe_in(list, window, |this: &mut Self, _, LineListEvent::Change(items), _, cx| {
                let shown: Vec<String> = items
                    .iter()
                    .map(|i| match &i.second {
                        Some(second) => format!("{} {second}", i.text),
                        None => i.text.to_string(),
                    })
                    .collect();
                this.last = format!("lines {}", shown.join(" | ")).into();
                cx.notify();
            }));
        }
        (tags, overrides)
    }

    fn select(this: &Entity<Self>, row: usize) -> impl Fn(&mut Window, &mut gpui_kit::App) + 'static {
        let this = this.clone();
        move |_, cx| {
            this.update(cx, |d, cx| {
                d.selected = row;
                cx.notify();
            })
        }
    }

    fn rows(&self, cx: &mut Context<Self>) -> crate::primitives::Stack {
        let me = cx.entity();
        let damage = {
            let mut row = PropertyRow::new("damage", "Damage", Width::FieldShort)
                .tip("damage", "Damage at close range.", "10")
                .editor(&self.damage)
                .selected(self.selected == 0)
                .on_select(Self::select(&me, 0));
            if let Some(was) = self.damage_was.clone() {
                let me = me.clone();
                row = row.changed(was.clone()).on_undo(move |window, cx| {
                    let was = was.clone();
                    me.update(cx, |d, cx| {
                        d.damage.update(cx, |f, cx| f.set_value(was, window, cx));
                        d.damage_was = None;
                        d.last = "Damage: undo".into();
                        cx.notify();
                    })
                });
            }
            row
        };
        vstack()
            .id("form")
            .child(damage)
            .child(
                PropertyRow::new("class", "Weapon class", Width::FieldShort)
                    .tip("weaponClass", "How the weapon is held and fired.", "rifle")
                    .editor(&self.class)
                    .selected(self.selected == 1)
                    .on_select(Self::select(&me, 1))
                    .on_use_parent(|_, _| {}),
            )
            .child(
                PropertyRow::new("model", "World model", Width::FieldShort)
                    .tip("worldModel", "The model drawn in the world.", "")
                    .editor(&self.model)
                    .changed("p7_zm_der_crate_01")
                    .on_undo(|_, _| {})
                    .selected(self.selected == 2)
                    .on_select(Self::select(&me, 2)),
            )
            .child(
                PropertyRow::new("model-view", "View model", Width::FieldShort)
                    .tip("viewModel", "", "")
                    .editor(&self.slow_model)
                    .problem(Some("No xmodel named ‘p7_zm_der_lamp’"))
                    .selected(self.selected == 3)
                    .on_select(Self::select(&me, 3)),
            )
            .child(
                PropertyRow::new("tint", "Tint", Width::FieldShort)
                    .tip("tint", "The colour the material is multiplied by.", "1 1 1 1")
                    .editor(&self.tint)
                    .selected(self.selected == 4)
                    .on_select(Self::select(&me, 4)),
            )
            .child(
                PropertyRow::new("fire-time", "Fire time", Width::FieldShort)
                    .tip("fireTime", "Seconds between shots.", "0.1")
                    .editor(&self.locked)
                    .disabled("Disabled by this type's deffile: only for burst weapons")
                    .selected(self.selected == 5)
                    .on_select(Self::select(&me, 5)),
            )
    }
}

impl Render for PropsDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.show {
            Show::Rows => self.rows(cx),
            Show::Numbers => vstack()
                .gap(Space::S3)
                .child(vstack().width(Width::FieldMedium).child(self.damage.clone()))
                .child(vstack().width(Width::FieldMedium).child(self.spread.clone()))
                // Narrower than 120 px: no − + buttons.
                .child(gpui_kit::div().w(gpui_kit::px(100.)).child(self.narrow.clone()))
                .child(vstack().width(Width::FieldMedium).child(self.locked.clone())),
            Show::Choice => vstack().gap(Space::S3).child(vstack().width(Width::FieldShort).child(self.class.clone())),
            Show::Reference => vstack()
                .gap(Space::S3)
                .child(vstack().width(Width::FieldMedium).child(self.model.clone()))
                .child(vstack().width(Width::FieldMedium).child(self.slow_model.clone())),
            Show::Colour => vstack().gap(Space::S3).child(self.tint.clone()).child(self.glow.clone()),
            Show::Sections => {
                let names = ["Crosshair Options", "Lock On Options", "Movement, Sprint and Lean", "Aim Assist ( Console )", "Strafe Movement Settings", "WallRun Movement Settings"];
                let mut rail = vstack().gap(Space::S0_5).pad(Space::S2).width(Width::SectionRail);
                for (i, name) in names.iter().enumerate() {
                    rail = rail.child(
                        RailItem::new(("rail", i), *name)
                            .selected(i == 1)
                            .changes((i == 1).then(|| SharedString::from("1 change"))),
                    );
                }
                let narrow = gpui_kit::div().w(gpui_kit::px(160.)).child(self.narrow.clone());
                let form = vstack()
                    .width(Width::Picker430)
                    .child(SectionHeading::new("Damage").first(true).detail("0 changed"))
                    .child(PropertyRow::new("s-spread", "Spread", Width::FieldShort).editor(&self.spread))
                    .child(PropertyRow::new("s-count", "Count", Width::FieldShort).editor_element(narrow))
                    .child(SectionHeading::new("Ammo Options").detail("1 changed"))
                    .child(FormSubheading::new("Optic 1"))
                    .child(PropertyRow::new("s-class", "Weapon class", Width::FieldShort).editor(&self.class))
                    .child(gpui_kit::div().h(gpui_kit::px(12.)))
                    .child(CollapsibleHeader::new("coll", "AssetViewer Preview Options").count("4 fields").status("all default").open(true))
                    .child(PropertyRow::new("s-tags", "Hide tags", Width::FieldShort).tall().no_strike().editor(&self.tags))
                    .child(PropertyRow::new("s-bones", "Bone Stabilizers", Width::FieldShort).tall().no_strike().editor(&self.bones))
                    .child(gpui_kit::div().h(gpui_kit::px(12.)))
                    .child(CollapsibleHeader::new("coll2", "MP Specific").count("1 field").status("all default"));
                hstack().gap(Space::S4).align(crate::primitives::Align::Start).child(rail).child(form)
            }
            Show::Lines => vstack()
                .gap(Space::S4)
                .child(vstack().width(Width::FieldMedium).child(self.tags.clone()))
                .child(vstack().width(Width::Picker430).child(self.overrides.clone())),
        };
        vstack()
            .gap(Space::S4)
            .child(body)
            .child(
                gpui_kit::div()
                    .id("last-event")
                    .role(Role::Status)
                    .aria_label("Last edit")
                    .aria_value(self.last.clone())
                    .test_support()
                    .child(text(Text::MonoSmall, self.last.clone()).fg(Fg::Subtle)),
            )
    }
}

fn demo(show: Show, key: &'static str, window: &mut Window, cx: &mut gpui_kit::App) -> gpui_kit::AnyElement {
    window.use_keyed_state(key, cx, |window, cx| PropsDemo::new(show, window, cx)).into_any_element()
}

pub fn stories() -> Stories {
    vec![
        Story { name: "props/rows", render: |window, cx| demo(Show::Rows, "props-rows", window, cx) },
        Story { name: "props/scrub-number", render: |window, cx| demo(Show::Numbers, "props-numbers", window, cx) },
        Story { name: "props/choice", render: |window, cx| demo(Show::Choice, "props-choice", window, cx) },
        Story { name: "props/ref-field", render: |window, cx| demo(Show::Reference, "props-ref", window, cx) },
        Story { name: "props/color", render: |window, cx| demo(Show::Colour, "props-color", window, cx) },
        Story { name: "props/completer", render: completer_story },
        Story { name: "props/line-list", render: |window, cx| demo(Show::Lines, "props-lines", window, cx) },
        Story { name: "props/sections", render: |window, cx| demo(Show::Sections, "props-sections", window, cx) },
        Story { name: "props/key-matrix", render: |window, cx| window.use_keyed_state("props-matrix", cx, |_, _| MatrixDemo { at: (0, 1), cleared: Vec::new() }).into_any_element() },
    ]
}

/// A damage-by-location grid: values, a changed square, a problem, and squares with no property.
struct MatrixDemo {
    at: (usize, usize),
    cleared: Vec<(usize, usize)>,
}

impl Render for MatrixDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::props::{KeyMatrix, MatrixCell, MatrixCellState};
        let rows: Vec<SharedString> = ["Zombie", "Dog", "Boss"].into_iter().map(Into::into).collect();
        let columns: Vec<SharedString> = ["Head", "Torso", "Arm", "Leg", "Model"].into_iter().map(Into::into).collect();
        let mut cells = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, column) in columns.iter().enumerate() {
                let (text, state) = match (r, c) {
                    _ if self.cleared.contains(&(r, c)) => ("", MatrixCellState::Value),
                    (1, 4) => ("", MatrixCellState::None),
                    (0, 1) => ("2.5", MatrixCellState::Changed),
                    (2, 0) => ("abc", MatrixCellState::Problem),
                    (_, 4) => ("c_zom_body", MatrixCellState::Value),
                    _ => ("1", MatrixCellState::Value),
                };
                let tip = if state == MatrixCellState::None { "No such property".to_owned() } else { format!("{}{column}\n{text}", row.to_lowercase()) };
                cells.push(MatrixCell { text: text.into(), tip: tip.into(), state });
            }
        }
        let me = cx.entity();
        let clear = cx.entity();
        let (r, c) = self.at;
        vstack()
            .gap(Space::S3)
            .width(Width::Picker430)
            .child(
                KeyMatrix::new("damage", "Damage by location", rows.clone(), columns.clone(), cells)
                    .selected(Some(self.at))
                    .on_select(move |r, c, _, cx| me.update(cx, |d, cx| {
                        d.at = (r, c);
                        cx.notify();
                    }))
                    .on_clear(move |_, cx| clear.update(cx, |d, cx| {
                        let at = d.at;
                        d.cleared.push(at);
                        cx.notify();
                    })),
            )
            .child(text(Text::Caption, format!("{} · {}", rows[r], columns[c])).fg(Fg::Muted))
    }
}

/// A Find box with a completer: type "wall" (prefix, case-sensitive: two rows), then ↑↓, Enter, Esc.
fn completer_story(window: &mut Window, cx: &mut gpui_kit::App) -> gpui_kit::AnyElement {
    use gpui_kit::{div, px};
    use crate::props::Completer;
    let input = window.use_keyed_state("completer-input", cx, |window, cx| crate::field::text_input("Find", window, cx));
    let completer = window.use_keyed_state("completer", cx, |window, cx| {
        let mut c = Completer::new(&input, window, cx);
        c.set_names(["wall", "wall_lit", "wall_dirty", "wallpaper", "Wall_caps", "floor", "floor_wet", "stone_wall", "ceiling"], cx);
        c
    });
    div().w(px(260.)).h(px(260.)).child(Completer::wrap(&completer, crate::textbox::TextBox::new(&input))).into_any_element()
}
