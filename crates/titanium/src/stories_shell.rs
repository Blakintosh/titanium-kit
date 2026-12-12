//! Stories for the Apex shell parts: the editor tab strip over its card, the title bar's search, the chip search
//! field, and the Explorer tree (nested, with marks, and headerless).

use std::collections::BTreeSet;

use gpui_kit::{AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, SharedString, UniformListScrollHandle, Window};

use crate::button::Button;
use crate::chips::{Chip, ChipEvent, ChipSearchField};
use crate::field::{TextInput, TextInputEvent, text_input};
use crate::icon::Icon;
use crate::menu::{MenuButton, MenuEntry};
use crate::primitives::{hstack, panel, text, vstack};
use crate::story::{Stories, Story};
use crate::tabs::{Tab, TabEvent, TabStrip};
use crate::theme::{Fg, Intent, Kind, Surface};
use crate::tokens::{ControlSize, Space, Text, Width};
use crate::tree::{Cell, Columns, TreeEvent, TreeGroup, TreeNode, TreeRow, TreeSource, TreeTable};

pub fn stories() -> Stories {
    vec![
        Story { name: "shell/tab-strip", render: |window, cx| tab_strip(window, cx, 14) },
        Story { name: "shell/tab-strip-few", render: |window, cx| tab_strip(window, cx, 3) },
        Story { name: "shell/tab-strip-icons", render: tab_strip_icons },
        Story { name: "shell/title-search", render: title_search },
        Story { name: "shell/chip-search", render: chip_search },
        Story { name: "shell/tree-nested", render: tree_nested },
        Story { name: "shell/tree-headerless", render: tree_headerless },
        Story {
            name: "shell/dividers",
            // The upright hairline between groups in a bar, and the flat one between rows.
            render: |_, _| {
                use crate::primitives::{Align, Divider, divider, divider_vertical};
                let bar = hstack()
                    .pad_x(Space::S2)
                    .gap(Space::S2)
                    .align(Align::Center)
                    .min_height(ControlSize::Large)
                    .child(text(Text::Body, "Undo"))
                    .child(text(Text::Body, "Redo"))
                    .child(divider_vertical())
                    .child(text(Text::Body, "Copy"))
                    .child(text(Text::Body, "Paste"))
                    .child(Divider::vertical())
                    .child(text(Text::Body, "Lock view"));
                vstack()
                    .width(Width::Picker430)
                    .child(
                        panel(Surface::Card)
                            .border(crate::theme::Border::Default)
                            .child(bar)
                            .child(divider())
                            .child(vstack().pad(Space::S3).child(text(Text::Body, "Rows below a flat divider").fg(Fg::Muted))),
                    )
                    .into_any_element()
            },
        },
        Story { name: "shell/collapsed-pane", render: collapsed_pane },
        Story { name: "shell/status-fields", render: status_fields },
        Story { name: "shell/overflow-toolbar", render: overflow_toolbar },
        Story { name: "shell/palette-glyphs", render: palette_glyphs },
    ]
}

// --- Palette rows with glyphs ------------------------------------------------------------------------------

/// The palette's rows with a glyph column: assets with their type family's hue, commands and a property in the
/// subtle colour, the second row selected.
fn palette_glyphs(_: &mut Window, cx: &mut App) -> AnyElement {
    use crate::palette::PaletteItem;
    let asset = |title: &str, glyph: &str, kind: Option<Kind>, detail: &str| PaletteItem {
        title: SharedString::from(title.to_owned()),
        detail: SharedString::from(detail.to_owned()),
        mono: true,
        glyph: Some(SharedString::from(glyph.to_owned())),
        glyph_kind: kind,
        ..Default::default()
    };
    let command = |title: &str, glyph: &str, key: Option<&str>| PaletteItem {
        title: SharedString::from(title.to_owned()),
        glyph: Some(SharedString::from(glyph.to_owned())),
        shortcut: key.map(|k| SharedString::from(k.to_owned())),
        ..Default::default()
    };
    let items = vec![
        asset("ar_standard_t7", "\u{2316}", Some(Kind::D), "weapon · weapons"),
        asset("p7_zm_der_banner_torn", "\u{25C7}", Some(Kind::A), "xmodel · props"),
        asset("mtl_banner_torn", "\u{25A8}", Some(Kind::B), "material · props"),
        asset("ai_zombie_walk_v1", "\u{2301}", Some(Kind::C), "xanim · anims"),
        asset("zm_castle_lightning", "\u{25C8}", None, "lightning · fx_rules"),
        command("View: Show Explorer", "\u{25E7}", Some("Ctrl+B")),
        command("Asset: Rename\u{2026}", "\u{270E}", Some("F2")),
        command("Fire time", "\u{2261}", None),
    ];
    crate::palette::preview(&items, Some(1), cx)
}

// --- Collapsed pane ----------------------------------------------------------------------------------------

/// A hidden Explorer's strip beside a card: hover lights it, Tab rings it, Enter or a click would bring the pane back.
fn collapsed_pane(_: &mut Window, _: &mut App) -> AnyElement {
    hstack()
        .grow()
        .gap(Space::S2)
        .child(crate::splitter::CollapsedPane::new("explorer-strip", "Show Explorer", "Show Explorer (Ctrl+B)"))
        .child(panel(Surface::Card).grow().pad(Space::S4).child(text(Text::Body, "The editor").fg(Fg::Muted)))
        .into_any_element()
}

// --- Status bar fields -------------------------------------------------------------------------------------

/// A status bar with a message, the right-hand text and two trailing fields, each its own element.
fn status_fields(_: &mut Window, _: &mut App) -> AnyElement {
    use crate::shell::{StatusBar, StatusField};
    vstack()
        .grow()
        .child(panel(Surface::Card).grow().pad(Space::S4).child(text(Text::Body, "Map view").fg(Fg::Muted)))
        .child(
            StatusBar::new()
                .message("Castle.map")
                .right("Grid 8")
                .field(StatusField::new("camera", "Camera position", "(0, 0, 64)").min_width(120.))
                .field(StatusField::new("selection", "Selection", "3 brushes").tooltip("Selected brushes")),
        )
        .into_any_element()
}

/// Two toolbars of the same eight buttons: one wide enough for all, one 190 px wide that folds the rest behind `»`.
fn overflow_toolbar(_: &mut Window, _: &mut App) -> AnyElement {
    use crate::overflow_toolbar::OverflowToolbar;
    use crate::titlebar_parts::ToolButton;
    let bar = |id: &'static str, width: f32| {
        let icons = [(Icon::Save, "Save"), (Icon::Undo, "Undo"), (Icon::Redo, "Redo"), (Icon::Copy, "Copy"), (Icon::Paste, "Paste"), (Icon::Lock, "Lock"), (Icon::Ban, "Disable"), (Icon::Plus, "Zoom in")];
        let mut bar = OverflowToolbar::new(id).label(id);
        for (i, (icon, name)) in icons.into_iter().enumerate() {
            if i == 2 || i == 5 {
                bar = bar.separator();
            }
            let on = name == "Lock";
            let mut button = ToolButton::new(SharedString::from(format!("{id}-{name}")), name).icon(icon);
            let mut entry = MenuEntry::item(name, |_, _| {}).icon(icon);
            if on {
                button = button.checked(true);
                entry = entry.checked(true);
            }
            bar = bar.item(button, entry);
        }
        crate::shell::Card::new().width_px(width).child(bar)
    };
    vstack().grow().gap(Space::S4).pad(Space::S4).child(bar("overflow-wide", 420.)).child(bar("overflow-narrow", 190.)).into_any_element()
}

// --- Tab strip ---------------------------------------------------------------------------------------------

struct DemoTab {
    title: &'static str,
    kind: Kind,
    preview: bool,
    changed: bool,
    problems: usize,
}

struct TabsDemo {
    tabs: Vec<DemoTab>,
    selected: usize,
    opened: usize,
    last: String,
}

const NAMES: [(&str, Kind); 14] = [
    ("zm_castle_banner", Kind::A),
    ("p7_zm_der_banner_torn_xmodel_lod0_final", Kind::B),
    ("ar_standard_t7", Kind::C),
    ("t7_weapon_vmp_base", Kind::D),
    ("fx_zm_castle_ambient_smoke", Kind::A),
    ("i_castle_banner_c", Kind::B),
    ("mp_vm_arms_base", Kind::C),
    ("sniper_fastbolt_t8", Kind::D),
    ("zm_castle_crate", Kind::A),
    ("lmg_standard", Kind::C),
    ("ai_zombie_base", Kind::D),
    ("p7_fxanim_banner_torn", Kind::B),
    ("camo_gold_diamond", Kind::A),
    ("smg_fastfire_t7", Kind::C),
];

impl TabsDemo {
    fn new(count: usize) -> Self {
        let tabs = NAMES
            .iter()
            .take(count)
            .enumerate()
            .map(|(i, (title, kind))| DemoTab {
                title,
                kind: *kind,
                preview: i == 2,
                changed: i == 0 || i == 4,
                problems: if i == 1 { 3 } else { usize::from(i == 4) },
            })
            .collect();
        TabsDemo { tabs, selected: 0, opened: count, last: "Nothing yet".into() }
    }

    fn close(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.tabs.remove(i);
        if self.selected > i || (self.selected == i && self.selected >= self.tabs.len()) {
            self.selected = self.selected.saturating_sub(1);
        }
    }

    fn apply(&mut self, event: TabEvent) {
        self.last = format!("{event:?}");
        match event {
            TabEvent::Select(i) => self.selected = i.min(self.tabs.len().saturating_sub(1)),
            TabEvent::Close(i) => self.close(i),
            TabEvent::Menu(_) | TabEvent::Keep(_) => {}
        }
    }

    fn open(&mut self) {
        let (title, kind) = NAMES[self.opened % NAMES.len()];
        self.opened += 1;
        self.tabs.push(DemoTab { title, kind, preview: false, changed: false, problems: 0 });
        self.selected = self.tabs.len() - 1;
        self.last = format!("Opened {title}");
    }
}

fn tab_strip(window: &mut Window, cx: &mut App, count: usize) -> AnyElement {
    let key = if count > 5 { "story-tabs" } else { "story-tabs-few" };
    let state = window.use_keyed_state(key, cx, move |_, _| TabsDemo::new(count));
    let demo = state.read(cx);
    let menu_for = |i: usize| {
        let (close, others) = (state.clone(), state.clone());
        vec![
            MenuEntry::item("Close", move |_, cx| {
                close.update(cx, |s, cx| {
                    s.close(i);
                    cx.notify();
                })
            }),
            MenuEntry::item("Close other tabs", move |_, cx| {
                others.update(cx, |s, cx| {
                    let keep = s.tabs.remove(i);
                    s.tabs.clear();
                    s.tabs.push(keep);
                    s.selected = 0;
                    cx.notify();
                })
            }),
            MenuEntry::item("Reveal in Explorer", |_, _| {}),
        ]
    };
    let tabs: Vec<Tab> = demo
        .tabs
        .iter()
        .enumerate()
        .map(|(i, t)| Tab::new(t.title).kind(t.kind).preview(t.preview).changed(t.changed).problems(t.problems).menu(menu_for(i)))
        .collect();
    let (selected, last) = (demo.selected, demo.last.clone());
    let on_event = state.clone();
    let add = state.clone();
    let strip = TabStrip::new("tabs", "Open assets", tabs, selected).height(TOP_ROW - 1.).on_event(move |event, _, cx| {
        on_event.update(cx, |s, cx| {
            s.apply(event);
            cx.notify();
        });
    });
    vstack()
        .gap(Space::S3)
        .child(editor_card(strip.into_any_element(), Some(Button::new("save", "Save").size(ControlSize::Compact).into_any_element())))
        .child(
            hstack()
                .gap(Space::S3)
                .child(Button::new("open-tab", "Open another asset").on_click(move |_, _, cx| {
                    add.update(cx, |s, cx| {
                        s.open();
                        cx.notify();
                    });
                }))
                .child(text(Text::Caption, format!("Last event: {last}")).fg(Fg::Muted)),
        )
        .into_any_element()
}

/// The card's top row in these stories, as Apex draws it: the strip is a pixel shorter and stands on the row's hairline.
const TOP_ROW: f32 = 36.;

/// An editor card headed by a top row holding `tabs`: the selected tab is the top of the editor under it.
fn editor_card(tabs: AnyElement, trailing: Option<AnyElement>) -> AnyElement {
    let mut row = crate::workspace::TopRow::new(TOP_ROW).tabs(Some(tabs));
    if let Some(t) = trailing {
        row = row.trailing(t);
    }
    crate::shell::Card::new()
        .height(170.)
        .child(row)
        .child(vstack().pad(Space::S4).gap(Space::S2).child(text(Text::BodyStrong, "Properties")).child(text(Text::Body, "The selected tab's editor").fg(Fg::Muted)))
        .into_any_element()
}

/// Tabs with a type icon each (an icon wins over a glyph), in their kind's colour; a stock one and a preview one.
fn tab_strip_icons(window: &mut Window, cx: &mut App) -> AnyElement {
    let selected = window.use_keyed_state("story-tab-icons", cx, |_, _| 1usize);
    let at = *selected.read(cx);
    let tabs = vec![
        Tab::new("ar_standard_t7").icon(Icon::Play).kind(Kind::C).changed(true),
        Tab::new("mtl_banner_torn").icon(Icon::Material).kind(Kind::B).problems(2),
        Tab::new("castle_sky").icon(Icon::Sun).glyph("\u{25C8}"),
        Tab::new("p7_zm_der_banner").icon(Icon::Folder).stock(true),
        Tab::new("fx_zm_castle_ambient_smoke").icon(Icon::Sun).kind(Kind::A).preview(true),
    ];
    let pick = selected.clone();
    let strip = TabStrip::new("tabs-icons", "Open assets", tabs, at).height(TOP_ROW - 1.).on_event(move |event, _, cx| {
        if let TabEvent::Select(i) = event {
            pick.update(cx, |s, cx| {
                *s = i;
                cx.notify();
            });
        }
    });
    vstack().gap(Space::S3).child(editor_card(strip.into_any_element(), None)).into_any_element()
}

// --- Title bar search --------------------------------------------------------------------------------------

/// The title bar with Go to asset centred on the window: once at full width, once in a bar too narrow for it, where
/// it gives way rather than crowding the menus.
fn title_search(_: &mut Window, _: &mut App) -> AnyElement {
    use crate::shell::TitleBar;
    use crate::titlebar_parts::{SearchTrigger, ToolButton};
    let menus = || hstack().gap(Space::S3).child(text(Text::Body, "File")).child(text(Text::Body, "Edit")).child(text(Text::Body, "View")).child(text(Text::Body, "Go"));
    let bar = |id: &'static str| {
        TitleBar::new()
            .caption(40.)
            .left(menus())
            .center(SearchTrigger::new(id, "Go to asset\u{2026}").shortcut("Ctrl+P").width(Width::FieldMedium))
            .right(ToolButton::new(SharedString::from(format!("{id}-save")), "Save").icon(Icon::Save))
    };
    vstack()
        .gap(Space::S4)
        .child(bar("go-to"))
        .child(text(Text::Caption, "Too narrow for it: the search gives way").fg(Fg::Subtle))
        .child(crate::shell::Card::new().width_px(360.).child(bar("go-to-narrow")))
        .into_any_element()
}

// --- Chip search field -------------------------------------------------------------------------------------

struct ChipDemo {
    input: Entity<TextInput>,
    raw: Vec<String>,
    last: String,
}

impl ChipDemo {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| text_input("Name, or type: gdt: prop: is:", window, cx));
        cx.subscribe_in(&input, window, |this: &mut ChipDemo, input, event: &TextInputEvent, window, cx| {
            if let TextInputEvent::PressEnter { .. } = event {
                let value = input.read(cx).value().trim().to_string();
                if value.contains(':') {
                    this.raw.push(value);
                    input.update(cx, |s, cx| s.replace_all("", window, cx));
                    cx.notify();
                }
            }
        })
        .detach(); // detach: the subscription lives as long as the demo's input.
        ChipDemo { input, raw: vec!["type:weapon".into(), "gdt:zm_castle".into()], last: "Nothing yet".into() }
    }

    fn chips(&self) -> Vec<Chip> {
        self.raw.iter().map(|r| Chip::new(r.replace(':', ": "), format!("Remove {r}"))).collect()
    }
}

fn filter_menu() -> MenuButton {
    MenuButton::new(
        "filters",
        "Filters",
        vec![
            MenuEntry::item("Changed", |_, _| {}).checked(true),
            MenuEntry::item("Off default", |_, _| {}),
            MenuEntry::item("Problems", |_, _| {}),
            MenuEntry::Separator,
            MenuEntry::item("Clear all filters", |_, _| {}),
        ],
    )
    .icon(Icon::Filter)
    .size(ControlSize::Compact)
}

fn chip_search(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("story-chips", cx, ChipDemo::new);
    let wrapped = window.use_keyed_state("story-chips-wrapped", cx, |window, cx| {
        let input = cx.new(|cx| text_input("Name, or type: gdt: prop: is:", window, cx));
        ChipDemo { input, raw: ["type:weapon", "gdt:zm_castle", "gdt:mp_common", "prop:damage>=40", "is:changed", "type:\"weapon camo\"", "prop:=reload"].map(String::from).to_vec(), last: String::new() }
    });
    let empty = window.use_keyed_state("story-chips-empty", cx, |window, cx| ChipDemo {
        input: cx.new(|cx| text_input("Name, or type: gdt: prop: is:", window, cx)),
        raw: Vec::new(),
        last: String::new(),
    });
    let demo = state.read(cx);
    let (input, chips, last) = (demo.input.clone(), demo.chips(), demo.last.clone());
    let on_event = state.clone();
    let wrapped_input = wrapped.read(cx).input.clone();
    let wrapped_chips = wrapped.read(cx).chips();
    let empty_input = empty.read(cx).input.clone();
    vstack()
        .gap(Space::S4)
        .child(text(Text::Caption, "Type type:rifle and press Enter to make a chip. Backspace at the start removes the last chip.").fg(Fg::Muted))
        .child(
            ChipSearchField::new("search", "Search assets", &input, chips)
                .placeholder("Name, or type: gdt: prop: is:")
                .trailing(filter_menu())
                .width(Width::Dialog560)
                .on_event(move |event, _, cx| {
                    on_event.update(cx, |s, cx| {
                        s.last = format!("{event:?}");
                        match event {
                            ChipEvent::Remove(i) if i < s.raw.len() => {
                                s.raw.remove(i);
                            }
                            ChipEvent::Clear => s.raw.clear(),
                            _ => {}
                        }
                        cx.notify();
                    });
                }),
        )
        .child(text(Text::Caption, format!("Last event: {last}")).fg(Fg::Muted))
        .child(text(Text::Caption, "Chips outgrow the row and wrap").fg(Fg::Subtle))
        .child(
            ChipSearchField::new("search-wrapped", "Search assets, many filters", &wrapped_input, wrapped_chips)
                .placeholder("Name, or type: gdt: prop: is:")
                .trailing(filter_menu())
                .width(Width::Dialog480),
        )
        .child(text(Text::Caption, "Empty, with its placeholder").fg(Fg::Subtle))
        .child(
            ChipSearchField::new("search-empty", "Search assets, empty", &empty_input, Vec::new())
                .placeholder("Name, or type: gdt: prop: is:")
                .trailing(filter_menu())
                .width(Width::Dialog480),
        )
        .into_any_element()
}

// --- Nested tree -------------------------------------------------------------------------------------------

#[derive(Clone)]
enum Entry {
    Group { label: &'static str, tip: Option<&'static str>, depth: u8, count: usize },
    Asset { title: &'static str, suffix: Option<&'static str>, kind: Kind, depth: u8, matched: Option<std::ops::Range<usize>>, cells: bool },
}

struct TreeDemo {
    entries: Vec<Entry>,
    closed: BTreeSet<usize>,
    selected: Option<usize>,
    visible: Vec<usize>,
}

impl TreeDemo {
    fn new() -> Self {
        let a = |title, suffix, kind, depth, matched, cells| Entry::Asset { title, suffix, kind, depth, matched, cells };
        let entries = vec![
            Entry::Group { label: "zm_castle", tip: Some("usermaps/zm_castle.gdt"), depth: 0, count: 5 },
            Entry::Group { label: "weapon", tip: None, depth: 1, count: 3 },
            a("ar_standard_t7", None, Kind::C, 2, Some(3..11), false),
            a("ar_damage_t7_with_a_very_long_asset_name_that_cannot_fit_in_the_row_even_at_this_width_because_it_keeps_going", None, Kind::C, 2, Some(3..9), true),
            a("smg_fastfire_t7", None, Kind::C, 2, None, true),
            Entry::Group { label: "xmodel", tip: None, depth: 1, count: 2 },
            a("p7_zm_der_banner_torn", None, Kind::B, 2, None, false),
            a("p7_zm_der_banner", None, Kind::B, 2, Some(0..2), false),
            Entry::Group { label: "mp_common", tip: Some("source_data/mp_common.gdt"), depth: 0, count: 3 },
            a("lmg_standard", Some("mp_common"), Kind::C, 1, None, false),
            a("camo_gold_diamond", Some("mp_common"), Kind::A, 1, Some(5..9), false),
            a("t7_weapon_vmp_base", Some("mp_common"), Kind::D, 1, None, false),
        ];
        let mut demo = TreeDemo { entries, closed: BTreeSet::new(), selected: Some(3), visible: Vec::new() };
        demo.refresh();
        demo
    }

    fn depth(entry: &Entry) -> u8 {
        match entry {
            Entry::Group { depth, .. } | Entry::Asset { depth, .. } => *depth,
        }
    }

    fn refresh(&mut self) {
        self.visible.clear();
        let mut hidden_below: Option<u8> = None;
        for (i, entry) in self.entries.iter().enumerate() {
            let depth = Self::depth(entry);
            if let Some(limit) = hidden_below {
                if depth > limit {
                    continue;
                }
                hidden_below = None;
            }
            self.visible.push(i);
            if matches!(entry, Entry::Group { .. }) && self.closed.contains(&i) {
                hidden_below = Some(depth);
            }
        }
    }
}

impl TreeSource for TreeDemo {
    fn row_count(&self) -> usize {
        self.visible.len()
    }

    fn row(&self, index: usize, _: &App) -> Option<TreeRow> {
        let i = *self.visible.get(index)?;
        Some(match self.entries.get(i)?.clone() {
            Entry::Group { label, tip, depth, count } => {
                let mut group = TreeGroup::new(label, self.closed.contains(&i)).depth(depth).count(count);
                // A GDT's marks: how many under it changed this session and have problems.
                if label == "zm_castle" {
                    group = group.counts(2, 1);
                }
                if let Some(tip) = tip {
                    group = group.tooltip(tip);
                }
                TreeRow::Group(group)
            }
            Entry::Asset { title, suffix, kind, depth, matched, cells } => {
                let mut node = TreeNode::new(title, title)
                    .kind(kind)
                    .depth(depth)
                    .selected(self.selected == Some(i))
                    .changed(matches!(title, "ar_standard_t7" | "smg_fastfire_t7"))
                    .problem(title == "p7_zm_der_banner");
                if title == "camo_gold_diamond" {
                    node = node.tag("overrides stock").italic(true);
                }
                if let Some(s) = suffix {
                    node = node.suffix(s);
                }
                if let Some(m) = matched {
                    node = node.matched(m);
                }
                if cells {
                    node = node.selection_box(None).cells(vec![
                        Cell::Badge { text: "weapon".into(), intent: None },
                        Cell::Status { text: "2 problems".into(), intent: Some(Intent::Danger) },
                    ]);
                }
                TreeRow::Node(node)
            }
        })
    }

    fn context_menu(&self, _: usize, _: &App) -> Vec<MenuEntry> {
        vec![MenuEntry::item("Open", |_, _| {}), MenuEntry::item("Copy name", |_, _| {})]
    }
}

fn tree_nested(window: &mut Window, cx: &mut App) -> AnyElement {
    let source = window.use_keyed_state("story-tree", cx, |_, _| TreeDemo::new());
    let scroll = window.use_keyed_state("story-tree-scroll", cx, |_, _| UniformListScrollHandle::new()).read(cx).clone();
    let on_event = source.clone();
    let columns = Columns { first: "Name".into(), rest: vec![("Type".into(), 80.), ("Problems".into(), 110.)] };
    panel(Surface::Card)
        .id("tree-card")
        .fill()
        .child(TreeTable::new("tree", "Assets", &source, &scroll, columns).on_event(move |event, _, cx| {
            on_event.update(cx, |s, cx| {
                match event {
                    TreeEvent::Select { index, .. } | TreeEvent::Activate { index } => s.selected = s.visible.get(index).copied(),
                    TreeEvent::ToggleGroup { index } => {
                        if let Some(&i) = s.visible.get(index)
                            && !s.closed.remove(&i)
                        {
                            s.closed.insert(i);
                        }
                        s.refresh();
                    }
                    TreeEvent::Check { .. } | TreeEvent::Context { .. } => {}
                }
                cx.notify();
            });
        }))
        .into_any_element()
}

// --- Headerless tree ---------------------------------------------------------------------------------------

/// A one-column tree under its pane's own title, so it has no header row: type icons, marks and a selection.
struct SidebarDemo {
    selected: usize,
}

impl TreeSource for SidebarDemo {
    fn row_count(&self) -> usize {
        8
    }

    fn row(&self, index: usize, _: &App) -> Option<TreeRow> {
        let node = |title: &'static str, icon: Icon, kind: Option<Kind>| {
            let n = TreeNode::new(title, title).icon(icon).depth(1).selected(self.selected == index);
            match kind {
                Some(k) => n.kind(k),
                None => n,
            }
        };
        Some(match index {
            0 => TreeRow::Group(TreeGroup::heading("Pinned")),
            1 => TreeRow::Group(TreeGroup::new("zm_castle", false).count(4).counts(1, 2).pinned(true)),
            2 => TreeRow::Node(node("ar_standard_t7", Icon::Play, Some(Kind::C)).changed(true)),
            3 => TreeRow::Node(node("mtl_banner_torn", Icon::Material, Some(Kind::B)).problem(true)),
            4 => TreeRow::Node(node("p7_zm_der_banner", Icon::Folder, None).tag("overrides stock").italic(true)),
            5 => TreeRow::Node(node("castle_sky", Icon::Sun, Some(Kind::A)).changed(true).problem(true)),
            6 => TreeRow::Group(TreeGroup::heading("All assets")),
            7 => TreeRow::Group(TreeGroup::new("mp_common", true).count(212).counts(0, 56)),
            _ => return None,
        })
    }

    fn context_menu(&self, _: usize, _: &App) -> Vec<MenuEntry> {
        Vec::new()
    }
}

fn tree_headerless(window: &mut Window, cx: &mut App) -> AnyElement {
    let source = window.use_keyed_state("story-tree-headerless", cx, |_, _| SidebarDemo { selected: 3 });
    let scroll = window.use_keyed_state("story-tree-headerless-scroll", cx, |_, _| UniformListScrollHandle::new()).read(cx).clone();
    let on_event = source.clone();
    let columns = Columns { first: "Assets".into(), rest: vec![] };
    crate::shell::Card::new()
        .width(Width::Sidebar)
        .height(300.)
        .child(vstack().pad_x(Space::S3).pad_y(Space::S2).child(text(Text::Caption, "Explorer").fg(Fg::Subtle)))
        .child(TreeTable::new("tree-headerless", "Assets", &source, &scroll, columns).headerless().on_event(move |event, _, cx| {
            if let TreeEvent::Select { index, .. } = event {
                on_event.update(cx, |s, cx| {
                    s.selected = index;
                    cx.notify();
                });
            }
        }))
        .into_any_element()
}

#[allow(dead_code)]
fn _label(s: &str) -> SharedString {
    SharedString::from(s.to_string())
}
