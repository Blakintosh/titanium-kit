//! L3 `TreeTable`: a virtualised list of group headers, item rows with columns, and checkbox child rows.
//! Blackbird's project tree (maps and mods, mod zones as checkboxes) and Apex's Explorer use it.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use crate::menu_view::ContextMenuExt as _;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, ElementId, Entity, MouseButton, MouseDownEvent, Pixels,
    point, HighlightStyle, InteractiveElement, IntoElement, Modifiers, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, StyledText, TestSupportExt, UnderlineStyle, UniformListScrollHandle, Window, div, px,
    uniform_list,
};

use crate::focus::FocusRing as _;
use crate::controls::Badge;
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::theme::{Fg, Intent, Kind, Palette, Theme};
use crate::tokens::{Radius, Space, Text};

/// One cell after the first column.
#[derive(Clone, Debug)]
pub enum Cell {
    Empty,
    Text { text: SharedString, fg: Fg, mono: bool },
    Badge { text: SharedString, intent: Option<Intent> },
    /// A coloured dot and text: "● 3 warnings".
    Status { text: SharedString, intent: Option<Intent> },
}

#[derive(Clone, Debug)]
pub enum TreeRow {
    Header { label: SharedString, count: usize, collapsed: bool },
    Item {
        /// Stable id (the project key), used for element ids and selection.
        key: SharedString,
        title: SharedString,
        subtitle: Option<SharedString>,
        favourite: bool,
        selected: bool,
        cells: Vec<Cell>,
    },
    /// A checkbox under an item (a mod's zone). `quiet` dims it while its item isn't the one in play (a mod that
    /// isn't selected); it still toggles.
    Check { key: SharedString, label: SharedString, checked: bool, quiet: bool },
    /// An item with everything `Item` has plus nesting, a suffix, a kind dot and a match highlight.
    Node(TreeNode),
    /// A heading that can nest under another (GDT, then type groups).
    Group(TreeGroup),
}

/// The pixels each nesting level indents a row: enough to read the nesting (the chevrons and glyphs line up by
/// level), little enough that a name three levels down keeps its room in a narrow pane.
pub const INDENT: f32 = 10.0;

/// An item row, built up from its key and title. `TreeRow::Item` is the same row at depth 0 with none of the
/// extras, kept so existing trees compile unchanged.
#[derive(Clone, Debug, Default)]
pub struct TreeNode {
    /// Stable id (the asset's key), used for element ids and selection.
    pub key: SharedString,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    /// Faint text after the title: a GDT's short name beside an asset in a by-type listing.
    pub suffix: Option<SharedString>,
    pub favourite: bool,
    pub selected: bool,
    /// Optional selection checkbox, with a reason when selection is locked.
    pub selection_box: bool,
    pub selection_locked: Option<SharedString>,
    /// The category dot before the title.
    pub kind: Option<Kind>,
    /// Nesting level; each level indents [`INDENT`].
    pub depth: u8,
    /// A glyph naming what the item is (its asset type), drawn in its kind's colour where the kind dot would be: a
    /// shape as well as a hue, so it reads without colour.
    pub glyph: Option<SharedString>,
    /// An icon naming what the item is, drawn at 14 px in the glyph's place and tinted as the glyph is. It wins over
    /// `code` and `glyph` when set.
    pub icon: Option<Icon>,
    /// A 2-character micro-code tile for niche asset types without an icon of their own, tinted as the glyph is. Wins
    /// over `glyph` when `icon` is unset.
    pub code: Option<SharedString>,
    /// Derived from the item it sits under: a ↳ before the glyph says so.
    pub derived: bool,
    /// The part of `title` (a byte range) that matched the search, drawn bold and underlined.
    pub match_range: Option<Range<usize>>,
    pub cells: Vec<Cell>,
    /// The title in italics: a thing that is not yours (Apex's stock assets, which ship with the game).
    pub italic: bool,
    /// A small badge after the title: "overrides stock".
    pub tag: Option<SharedString>,
    /// Edited this session: a ● in the marks slot at the row's end.
    pub changed: bool,
    /// Has validation problems: a ⚠ in the marks slot.
    pub problem: bool,
    /// A chevron before the row, for an item that holds others under it: `Some(collapsed)`. A click on it is a
    /// [`TreeEvent::ToggleGroup`].
    pub chevron: Option<bool>,
    /// Keeps the chevron's room on a row with none, so the titles of a tree's items line up whether or not they hold others.
    pub chevron_gap: bool,
}

impl TreeNode {
    pub fn new(key: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        TreeNode { key: key.into(), title: title.into(), ..Default::default() }
    }
    pub fn depth(mut self, depth: u8) -> Self {
        self.depth = depth;
        self
    }
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
    pub fn suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = Some(kind);
        self
    }
    /// A type glyph in place of the kind dot (coloured by the kind when there is one).
    pub fn glyph(mut self, glyph: impl Into<SharedString>) -> Self {
        self.glyph = Some(glyph.into());
        self
    }
    /// An icon in place of the kind dot or glyph (coloured by the kind when there is one). It wins over `code` and `glyph`.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    /// A 2-character micro-code tile in place of the kind dot or glyph (coloured by the kind when there is one).
    pub fn code(mut self, code: impl Into<SharedString>) -> Self {
        self.code = Some(code.into());
        self
    }
    /// Marks the item as derived from the one it sits under.
    pub fn derived(mut self, derived: bool) -> Self {
        self.derived = derived;
        self
    }
    pub fn favourite(mut self, favourite: bool) -> Self {
        self.favourite = favourite;
        self
    }
    /// A separate hit target for adding or removing this row without a modifier. The box reflects
    /// `selected` and emits the same toggle event as Ctrl+click. Space toggles it when focused.
    pub fn selection_box(mut self, locked: Option<SharedString>) -> Self {
        self.selection_box = true;
        self.selection_locked = locked;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Bold and underline `range` (bytes of the title) as the matched part. Ignored when it isn't a valid slice.
    pub fn matched(mut self, range: Range<usize>) -> Self {
        self.match_range = Some(range);
        self
    }
    pub fn cells(mut self, cells: Vec<Cell>) -> Self {
        self.cells = cells;
        self
    }
    /// Draw the title in italics.
    pub fn italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }
    /// A neutral badge after the title.
    pub fn tag(mut self, tag: impl Into<SharedString>) -> Self {
        self.tag = Some(tag.into());
        self
    }
    /// The changed mark (a dot in a pill tinted amber): changed this session.
    pub fn changed(mut self, changed: bool) -> Self {
        self.changed = changed;
        self
    }
    /// The problems mark (a warning triangle in a pill tinted rose).
    pub fn problem(mut self, problem: bool) -> Self {
        self.problem = problem;
        self
    }
    /// A chevron for an item with items under it; `collapsed` says which way it points.
    pub fn chevron(mut self, collapsed: bool) -> Self {
        self.chevron = Some(collapsed);
        self
    }
    /// Leaves the chevron's room on a row that has none.
    pub fn chevron_gap(mut self, gap: bool) -> Self {
        self.chevron_gap = gap;
        self
    }
}

/// A heading row: a chevron, a label, and an optional count.
#[derive(Clone, Debug, Default)]
pub struct TreeGroup {
    pub label: SharedString,
    pub count: Option<usize>,
    pub collapsed: bool,
    /// Nesting level; each level indents [`INDENT`].
    pub depth: u8,
    /// Shown on hover when the label is shortened (a GDT's file name without folder or extension).
    pub tooltip: Option<SharedString>,
    /// Faint text after the label (the one type a GDT holds).
    pub suffix: Option<SharedString>,
    /// Something under this group was edited this session (● at the row's end, also while it is folded).
    pub changed: bool,
    /// Something under this group has validation problems (⚠ at the row's end).
    pub problem: bool,
    /// How many items under it are changed, and have problems: the marks say the number when it is over 0.
    pub changed_count: usize,
    pub problem_count: usize,
    /// Draws a pin mark after the label (a pinned GDT).
    pub pinned: bool,
    /// A section heading ("Pinned", "All assets"): a small faint caption with no chevron that nothing folds.
    pub heading: bool,
}

impl TreeGroup {
    /// A section heading: a caption over the rows below it.
    pub fn heading(label: impl Into<SharedString>) -> Self {
        TreeGroup { label: label.into(), heading: true, ..Default::default() }
    }
    pub fn suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }
    pub fn changed(mut self, changed: bool) -> Self {
        self.changed = changed;
        self
    }
    pub fn problem(mut self, problem: bool) -> Self {
        self.problem = problem;
        self
    }
    /// The numbers the ✎ and ⚠ marks say ("✎ 2", "⚠ 56"); a count over 0 lights its mark.
    pub fn counts(mut self, changed: usize, problems: usize) -> Self {
        self.changed_count = changed;
        self.problem_count = problems;
        self.changed |= changed > 0;
        self.problem |= problems > 0;
        self
    }
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }
    pub fn new(label: impl Into<SharedString>, collapsed: bool) -> Self {
        TreeGroup { label: label.into(), collapsed, ..Default::default() }
    }
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }
    pub fn depth(mut self, depth: u8) -> Self {
        self.depth = depth;
        self
    }
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

/// What the tree reads. Implemented by the app.
pub trait TreeSource: 'static {
    fn row_count(&self) -> usize;
    fn row(&self, index: usize, cx: &App) -> Option<TreeRow>;
    /// The right-click menu for an item row.
    fn context_menu(&self, index: usize, cx: &App) -> Vec<MenuEntry>;
    /// Marks on the scrollbar's track: where in the list (0 at the top, 1 at the bottom) something changed or has
    /// problems, so it can be found without scrolling. None by default.
    fn scroll_marks(&self, _cx: &App) -> Vec<crate::list::ScrollMark> {
        Vec::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeEvent {
    /// A click on an item: plain, Ctrl (toggle) or Shift (range).
    Select { index: usize, toggle: bool, range: bool },
    /// Double-click or Enter on an item.
    Activate { index: usize },
    /// A header's chevron.
    ToggleGroup { index: usize },
    /// A checkbox row.
    Check { index: usize, checked: bool },
    /// A right-click on an item, before its menu opens: the app can select the row first, as a Windows tree does.
    Context { index: usize },
}

pub type TreeHandler = Rc<dyn Fn(TreeEvent, &mut Window, &mut App)>;

/// Column header plus fixed widths for the cells after the first (flexible) column.
#[derive(Clone, Debug)]
pub struct Columns {
    pub first: SharedString,
    pub rest: Vec<(SharedString, f32)>,
}

#[derive(IntoElement)]
pub struct TreeTable<S: TreeSource> {
    id: SharedString,
    label: SharedString,
    source: Entity<S>,
    scroll: UniformListScrollHandle,
    columns: Columns,
    on_event: Option<TreeHandler>,
    key_context: &'static str,
    row_height: f32,
    headerless: bool,
}

impl<S: TreeSource> TreeTable<S> {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        source: &Entity<S>,
        scroll: &UniformListScrollHandle,
        columns: Columns,
    ) -> Self {
        TreeTable {
            id: id.into(),
            label: label.into(),
            source: source.clone(),
            scroll: scroll.clone(),
            columns,
            on_event: None,
            key_context: "TreeTable",
            row_height: ROW_HEIGHT,
            headerless: false,
        }
    }

    /// No column header: the rows start at the top. For a one-column tree whose pane already says what it lists (a
    /// sidebar under its own title), where a header row would only repeat it.
    pub fn headerless(mut self) -> Self {
        self.headerless = true;
        self
    }

    /// The rows' height: 30 px by default; 24 px for a compact list.
    pub fn row_height(mut self, height: f32) -> Self {
        self.row_height = height;
        self
    }

    /// The key context the tree sets, so an app can bind keys that work only while the tree has focus.
    pub fn key_context(mut self, context: &'static str) -> Self {
        self.key_context = context;
        self
    }

    pub fn on_event(mut self, handler: impl Fn(TreeEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_event = Some(Rc::new(handler));
        self
    }
}

const ROW_HEIGHT: f32 = 30.0;

impl<S: TreeSource> RenderOnce for TreeTable<S> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = crate::focus::handle(&ElementId::from(self.id.clone()), true, window, cx);
        // Kept where an event handler (outside paint) can ask whether the tree has the keyboard: see `has_focus`.
        cx.default_global::<TreeFocus>().0.insert(self.id.clone(), focus.clone());
        // Where the selected row was last drawn, for Shift+F10 and the Menu key.
        let anchor: Entity<Option<Bounds<Pixels>>> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-anchor", self.id))), cx, |_, _| None);
        let anchor_for_rows = anchor.clone();
        // The keyboard's position: a row index, set by clicks and the keys. Groups can hold it too.
        let cursor: Entity<Option<usize>> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-cursor", self.id))), cx, |_, _| None);
        // Whether the cursor was last put there by the keys. A click moves it too, but draws no outline: the outline
        // is for someone steering by keyboard, and a clicked group header kept a box around it.
        let by_keys: Entity<bool> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-by-keys", self.id))), cx, |_, _| true);
        // Focus arriving by Tab shows the ring; arriving by a click doesn't, and a later shortcut (Ctrl+C) doesn't
        // bring it back: only the tree's own navigation keys do.
        window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-focus-in", self.id))), cx, {
            let (focus, by_keys) = (focus.clone(), by_keys.clone());
            move |window, cx| {
                window.on_focus_in(&focus, cx, move |window, cx| {
                    let keyboard = window.last_input_was_keyboard();
                    by_keys.update(cx, |b, _| *b = keyboard);
                })
            }
        });
        let p = Theme::get(cx).palette;
        let (size, line, _, face) = Text::Body.metrics();
        let count = self.source.read(cx).row_count();
        let header = (!self.headerless).then(|| div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(26.))
            .px(px(12.))
            .gap(px(8.))
            .border_b_1()
            .border_color(p.border.hsla())
            .text_size(px(crate::tokens::Text::Caption.size_px()))
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(p.subtle.hsla())
            .child(div().flex_1().min_w_0().child(self.columns.first.clone()))
            .children(self.columns.rest.iter().map(|(name, width)| div().flex_none().w(px(*width)).child(name.clone()))));
        let entity = self.source.clone();
        let handler = self.on_event.clone();
        let keys = keyboard(self.source.clone(), self.on_event.clone(), cursor.clone(), by_keys.clone(), self.scroll.clone(), self.row_height);
        let row_height = self.row_height;
        let scroll_marks: Vec<(f32, gpui_kit::Hsla)> =
            self.source.read(cx).scroll_marks(cx).into_iter().map(|m| (m.at, Theme::get(cx).palette.intent(m.intent).hsla())).collect();
        let cursor_for_rows = cursor.clone();
        let focused = focus.is_focused(window);
        // The selection is in the accent while the keyboard is in the tree, and neutral while it is elsewhere.
        let active = focus.contains_focused(window, cx);
        let ring = *by_keys.read(cx);
        let widths: Rc<Vec<f32>> = Rc::new(self.columns.rest.iter().map(|(_, w)| *w).collect());
        let list_id = SharedString::from(format!("{}-rows", self.id));
        let tree = div()
            .id(self.id)
            .role(Role::Tree)
            .aria_label(self.label)
            .test_support()
            .key_context(self.key_context)
            // One tab stop for the whole tree; the arrows, Home, End and the page keys move within it.
            .track_focus(&focus);
        let tree = if ring { tree.focus_ring(cx) } else { tree.border_1().border_color(gpui_kit::transparent_black()) };
        tree
            // The keyboard's right-click (BB-WIN-07): the selected row's menu opens where a right-click on it would.
            .on_key_down(keys)
            .on_key_down(move |event, window, cx| {
                let k = &event.keystroke;
                if !crate::menu::is_menu_key(k) {
                    return;
                }
                let Some(row) = *anchor.read(cx) else { return };
                cx.stop_propagation();
                crate::menu::right_click_at(point(row.left() + px(40.), row.center().y), window, cx);
            })
                        .size_full()
            .flex()
            .flex_col()
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(p.fg.hsla())
            .children(header)
            .child(crate::list::with_marked_scrollbar(
                uniform_list(list_id, count, move |range, _, cx| {
                    let rows: Vec<(usize, TreeRow, Vec<MenuEntry>)> = {
                        let source = entity.read(cx);
                        range
                            .filter_map(|i| {
                                let row = source.row(i, cx)?;
                                let menu = matches!(
                                    row,
                                    TreeRow::Item { .. } | TreeRow::Node(_) | TreeRow::Group(_) | TreeRow::Header { .. }
                                )
                                .then(|| source.context_menu(i, cx))
                                .unwrap_or_default();
                                Some((i, row, menu))
                            })
                            .collect()
                    };
                    let at = *cursor_for_rows.read(cx);
                    rows.into_iter()
                        .map(|(i, row, menu)| {
                            let on_cursor = focused && *by_keys.read(cx) && at == Some(i);
                            let ctx = RowCtx {
                                by_keys: &by_keys,
                                widths: &widths,
                                handler: handler.clone(),
                                anchor: &anchor_for_rows,
                                cursor: &cursor_for_rows,
                                on_cursor,
                                active,
                                row_height,
                            };
                            render_row(i, row, menu, &ctx, cx)
                        })
                        .collect::<Vec<AnyElement>>()
                })
                .size_full()
                .track_scroll(&self.scroll),
                &self.scroll,
                scroll_marks,
            ))
    }
}

/// A group's heading row ("Maps 3"), which folds the group.
fn header_row(
    index: usize,
    group: TreeGroup,
    on_cursor: bool,
    row_height: f32,
    look: &Look,
    p: &Palette,
) -> impl StatefulInteractiveElement + ParentElement + Styled + IntoElement + use<> {
    let TreeGroup { label, count, collapsed, depth, tooltip, suffix, changed, problem, changed_count, problem_count, pinned, heading } = group;
    let hover = look.hover;
    let _ = heading;
    // A top-level group (a GDT) leads at 14 px, a type group under it (image, xmodel) at 13. Rows keep the list's one
    // height: it spaces rows by the first row's, and a wrapper slot to absorb taller rows swallowed row clicks.
    let (height, size) = if depth == 0 { (row_height, 14.) } else { (row_height - 2., 13.) };
    let mut el = div()
        .id(("header", index))
        .role(Role::RowHeader)
        .aria_label(label.clone())
        .aria_expanded(!collapsed)
        .test_support()
        .w_full()
        .h(px(height))
        // Where the keyboard is: the same ring a focused control gets.
        .border_1()
        .rounded(Radius::Sm.px())
        .border_color(if on_cursor { p.accent.hsla() } else { gpui_kit::transparent_black() })
        .pl(px(6. + INDENT * f32::from(depth)))
        .pr(px(10.))
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .text_size(px(size))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(p.fg.hsla())
        .child(div().flex_none().child(if collapsed { Icon::ChevronRight.xsmall() } else { Icon::ChevronDown.xsmall() }))
        .child(div().min_w_0().truncate().child(label))
        .children(pinned.then(|| div().flex_none().text_color(p.subtle.hsla()).child(Icon::Star.xsmall())))
        .children(suffix.map(|s| {
            div().flex_1().min_w_0().truncate().font_weight(gpui_kit::FontWeight::NORMAL).text_size(px(crate::tokens::Text::Micro.size_px())).text_color(p.subtle.hsla()).child(s)
        }))
        .children(count.map(|n| {
            div()
                .flex_none()
                .font_family(Text::MonoSmall.family())
                .text_size(px(crate::tokens::Text::Micro.size_px()))
                .font_weight(gpui_kit::FontWeight::NORMAL)
                .text_color(p.subtle.hsla())
                .child(n.to_string())
        }))
        .child(marks(Marks { changed, problem, changed_count, problem_count }, look, p));
    if let Some(tip) = tooltip {
        el = el.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
    }
    el
}

/// The chevron of an item that holds others: its click folds them and goes no further.
fn chevron_button<F: Fn(&ClickEvent, &mut Window, &mut App) + 'static>(
    index: usize,
    collapsed: bool,
    toggle: F,
    p: &Palette,
) -> impl IntoElement + use<F> {
    let hover = p.hover;
    div()
        .id(("chevron", index))
        .role(Role::Button)
        .aria_label(if collapsed { "Expand" } else { "Collapse" })
        .aria_expanded(!collapsed)
        .test_support()
        .flex_none()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(Radius::Xs.px())
        .text_color(p.muted.hsla())
        .hover(move |s| s.bg(hover.hsla()))
        .child(if collapsed { Icon::ChevronRight.xsmall() } else { Icon::ChevronDown.xsmall() })
        // The press is the chevron's own: it must not also select the row.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            toggle(event, window, cx);
        })
}

/// A section heading: a faint caption sitting on the bottom of its row, over what it heads.
fn heading_row(index: usize, label: SharedString, p: &Palette) -> AnyElement {
    div()
        .id(("heading", index))
        .role(Role::Heading)
        .aria_label(label.clone())
        .test_support()
        .w_full()
        .h(px(28.))
        .px(px(10.))
        .pb(px(4.))
        .flex()
        .items_end()
        .text_size(px(crate::tokens::Text::Micro.size_px()))
        .text_color(p.subtle.hsla())
        .child(label)
        .into_any_element()
}

/// What a row's end says: changed this session, has problems, and how many under a group.
#[derive(Clone, Copy, Default)]
struct Marks {
    changed: bool,
    problem: bool,
    changed_count: usize,
    problem_count: usize,
}

/// The marks at a row's end: changed this session (a filled dot) and has problems (a warning triangle), each a
/// borderless pill tinted with its intent, the symbol and a count on a group in the intent's colour. Two shapes as
/// well as two colours, so they read for low vision and colour blindness alike (issue #1: a 6 px dot wasn't enough).
/// The icons are the kit's own vectors: the text ⚠ falls back to a colour emoji. Under a contrast theme there is no
/// tint, so the pill keeps an edge in its intent.
fn marks(m: Marks, look: &Look, p: &Palette) -> gpui_kit::Div {
    let forced = look.forced;
    let chip = |id: &'static str, symbol: AnyElement, n: usize, color: gpui_kit::Hsla, tip: &'static str| {
        let pill = div()
            .id(id)
            .flex_none()
            .h(px(18.))
            .px(px(5.))
            .gap(px(4.))
            .flex()
            .items_center()
            .rounded(Radius::Xs.px())
            .text_color(color)
            .font_family(Text::MonoSmall.family())
            .text_size(px(Text::MonoSmall.size_px()))
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .child(symbol)
            .children((n > 0).then(|| n.to_string()))
            .tooltip(move |window, cx| crate::tooltip::view(tip, window, cx));
        if forced { pill.border_1().border_color(color) } else { pill.bg(color.opacity(0.14)) }
    };
    let mut row = div().flex_none().flex().items_center().justify_end().gap(px(4.));
    if m.changed {
        let caution = p.caution.hsla();
        let dot = div().size(px(6.)).bg(caution).into_any_element();
        row = row.child(chip("mark-changed", dot, m.changed_count, caution, "Changed this session"));
    }
    if m.problem {
        let icon = Icon::Warning.xsmall().into_any_element();
        row = row.child(chip("mark-problem", icon, m.problem_count, p.danger.hsla(), "Has validation problems"));
    }
    row
}

/// The neutral fills a row draws with, worked out once per row.
struct Look {
    /// Under the pointer.
    hover: gpui_kit::Hsla,
    /// A quiet pill (a tag), and a selection while the tree doesn't have the keyboard.
    neutral: gpui_kit::Hsla,
    /// A Windows contrast theme: edges, no tints.
    forced: bool,
}

impl Look {
    fn new(cx: &App) -> Self {
        let forced = crate::theme::forced_colors(cx);
        Look {
            hover: crate::primitives::whisper(cx),
            neutral: crate::primitives::neutral_wash(cx),
            forced,
        }
    }
}

/// What a row needs from the tree around it.
struct RowCtx<'a> {
    widths: &'a [f32],
    handler: Option<TreeHandler>,
    anchor: &'a Entity<Option<Bounds<Pixels>>>,
    cursor: &'a Entity<Option<usize>>,
    by_keys: &'a Entity<bool>,
    /// The keyboard is on this row (and the tree has focus).
    on_cursor: bool,
    /// The keyboard is in the tree: the selection is drawn in the accent, not the neutral.
    active: bool,
    row_height: f32,
}

fn render_row(index: usize, row: TreeRow, menu: Vec<MenuEntry>, ctx: &RowCtx<'_>, cx: &App) -> AnyElement {
    let (widths, handler, anchor, on_cursor) = (ctx.widths, ctx.handler.clone(), ctx.anchor, ctx.on_cursor);
    let p = Theme::get(cx).palette;
    let look = Look::new(cx);
    let cursor = ctx.cursor.clone();
    let by_keys = ctx.by_keys.clone();
    let emit = move |event: TreeEvent| {
        let handler = handler.clone();
        let cursor = cursor.clone();
        let by_keys = by_keys.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            // A click moves the keyboard's position too, without the keyboard's outline.
            cursor.update(cx, |c, _| *c = Some(index));
            by_keys.update(cx, |b, _| *b = false);
            if let Some(h) = &handler {
                h(event, window, cx);
            }
        }
    };
    match row {
        TreeRow::Header { label, count, collapsed } => with_menu(
            header_row(index, TreeGroup::new(label, collapsed).count(count), on_cursor, ctx.row_height, &look, &p)
                .on_click(emit(TreeEvent::ToggleGroup { index })),
            menu,
        ),
        TreeRow::Group(group) if group.heading => heading_row(index, group.label, &p),
        TreeRow::Group(group) => {
            with_menu(header_row(index, group, on_cursor, ctx.row_height, &look, &p).on_click(emit(TreeEvent::ToggleGroup { index })), menu)
        }
        row @ (TreeRow::Item { .. } | TreeRow::Node(_)) => {
            let TreeNode { key, title, subtitle, suffix, favourite, selected, kind, depth, glyph, icon, code, derived, match_range, cells, italic, tag, changed, problem, chevron, chevron_gap, selection_box, selection_locked } = match row {
                TreeRow::Item { key, title, subtitle, favourite, selected, cells } => {
                    TreeNode { key, title, subtitle, favourite, selected, cells, ..Default::default() }
                }
                TreeRow::Node(node) => node,
                _ => return div().into_any_element(),
            };
            let check = selection_box.then(|| {
                let toggle = emit(TreeEvent::Select { index, toggle: true, range: false });
                let check = crate::controls::Checkbox::new(SharedString::from(format!("select:{key}")), title.clone(), selected)
                    .label_hidden()
                    .tab_stop(false)
                    .on_toggle(move |_, window, cx| {
                        cx.stop_propagation();
                        toggle(&ClickEvent::default(), window, cx);
                    });
                match selection_locked {
                    Some(reason) => check.disabled(reason),
                    None => check,
                }
            });
            let first = first_column(&title, match_range, Lead { favourite, kind, glyph, icon, code, derived }, suffix, subtitle, italic, tag, selected, &look, &p);
            let mut el = div()
                .id(SharedString::from(format!("p:{key}")))
                .role(Role::TreeItem)
                // Named by what it shows: a screen reader reads the title, not the app's key (the key is the id).
                .aria_label(title)
                .aria_selected(selected)
                .test_support()
                .w_full()
                .h(px(ctx.row_height))
                // A derived item's ↳ stands in the indent it nests by, so it costs its name no room.
                .pl(px(6. + INDENT * f32::from(if derived { depth.saturating_sub(1) } else { depth })))
                .pr(px(12.))
                .flex()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                // The selection bar's 3 px is always there, so selecting a row doesn't shift its content.
                .border_l(px(3.))
                .border_color(gpui_kit::transparent_black())
                .children(chevron.map(|collapsed| chevron_button(index, collapsed, emit(TreeEvent::ToggleGroup { index }), &p)))
                .children((chevron.is_none() && chevron_gap).then(|| div().flex_none().w(px(16.))))
                .children(check)
                .child(first)
                .children(cells.into_iter().zip(widths.iter()).map(|(cell, w)| div().flex_none().w(px(*w)).child(render_cell(cell, cx))))
                .children((changed || problem).then(|| marks(Marks { changed, problem, ..Marks::default() }, &look, &p)));
            el = if selected {
                let anchor = anchor.clone();
                // The 3 px bar is what reaches 3:1 against the pane in every theme (a tint alone is 1.1:1 in Light); the
                // wash under it is the accent while the keyboard is in the tree and a neutral while it is elsewhere, so
                // one selection reads at a glance and the focused pane is the one in colour. A contrast theme has no
                // tints: the bar and a 1 px edge carry it.
                let (bar, wash) = if ctx.active || look.forced {
                    (p.accent.hsla(), crate::primitives::selection_wash(cx))
                } else {
                    (p.muted.hsla(), look.neutral)
                };
                let el = el.relative().bg(wash).border_color(bar);
                let el = if look.forced { el.child(div().absolute().inset_0().border_1().border_color(bar)) } else { el };
                el.on_prepaint(move |bounds, _, cx| anchor.update(cx, |a, _| *a = Some(bounds)))
            } else {
                let hover = look.hover;
                el.hover(move |s| s.bg(hover))
            };
            let handler_for_click = emit(TreeEvent::Select { index, toggle: false, range: false });
            let toggle = emit(TreeEvent::Select { index, toggle: true, range: false });
            let range = emit(TreeEvent::Select { index, toggle: false, range: true });
            let activate = emit(TreeEvent::Activate { index });
            let context = {
                let handler = ctx.handler.clone();
                let cursor = ctx.cursor.clone();
                move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    cursor.update(cx, |c, _| *c = Some(index));
                    if let Some(h) = &handler {
                        h(TreeEvent::Context { index }, window, cx);
                    }
                }
            };
            let el = el.on_mouse_down(MouseButton::Right, context).on_click(move |event, window, cx| {
                let modifiers: Modifiers = event.modifiers();
                if event.click_count() >= 2 {
                    activate(event, window, cx);
                } else if modifiers.control {
                    toggle(event, window, cx);
                } else if modifiers.shift {
                    range(event, window, cx);
                } else {
                    handler_for_click(event, window, cx);
                }
            });
            with_menu(el, menu)
        }
        TreeRow::Check { key, label, checked, quiet } => {
            let check = crate::controls::Checkbox::new(SharedString::from(format!("zc:{key}")), label, checked).mono().tab_stop(false).on_toggle({
                let emit = emit(TreeEvent::Check { index, checked: !checked });
                move |_, window, cx| emit(&ClickEvent::default(), window, cx)
            });
            let edge = if on_cursor { p.accent.hsla() } else { gpui_kit::transparent_black() };
            let row = div().id(SharedString::from(format!("z:{key}"))).w_full().h(px(26.)).pl(px(37.)).flex().items_center();
            let row = row.border_1().border_color(edge).rounded(Radius::Xs.px());
            if quiet { row.opacity(0.5) } else { row }.child(check).into_any_element()
        }
    }
}

/// `el`, with `menu` as its right-click menu when there is one.
fn with_menu(
    el: impl InteractiveElement + ParentElement + Styled + IntoElement + 'static,
    menu: Vec<MenuEntry>,
) -> AnyElement {
    if menu.is_empty() {
        el.into_any_element()
    } else {
        let menu = Rc::new(menu);
        el.context_menu(menu.clone()).into_any_element()
    }
}

/// What leads an item's title: the favourite star, the derived arrow, and the type glyph or kind dot.
struct Lead {
    favourite: bool,
    kind: Option<Kind>,
    glyph: Option<SharedString>,
    icon: Option<Icon>,
    code: Option<SharedString>,
    derived: bool,
}

/// The first column of an item row: favourite star, ↳ when derived, type glyph (or kind dot), title, then the
/// outlined tag, the faint suffix and the subtitle.
#[allow(clippy::too_many_arguments, reason = "the parts of one row's first column")]
fn first_column(
    title: &SharedString,
    match_range: Option<Range<usize>>,
    lead: Lead,
    suffix: Option<SharedString>,
    subtitle: Option<SharedString>,
    italic: bool,
    tag: Option<SharedString>,
    selected: bool,
    look: &Look,
    p: &Palette,
) -> gpui_kit::Div {
    let Lead { favourite, kind, glyph, icon, code, derived } = lead;
    // Faint text on the selection tint falls under 4.5:1 in the dark themes: it steps up to muted there.
    let faint = if selected { p.muted } else { p.subtle };
    let glyph_color = kind.map_or(p.muted, |k| p.kind(k));
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .overflow_hidden()
        .children(favourite.then(|| div().flex_none().text_color(p.caution.hsla()).child(Icon::Star.xsmall())))
        .children(derived.then(|| {
            div()
                .id("derived")
                .flex_none()
                .w(px(INDENT - 4.))
                .text_color(faint.hsla())
                .text_size(px(crate::tokens::Text::Caption.size_px()))
                .child("↳")
                .tooltip(|window, cx| crate::tooltip::view("Derived from the asset above", window, cx))
        }))
        .children(match (icon, code, glyph) {
            (Some(i), _, _) => Some(div().flex_none().w(px(16.)).flex().justify_center().text_color(glyph_color.hsla()).child(i.small()).into_any_element()),
            (None, Some(c), _) => Some(crate::icon::code_badge(c, glyph_color, look.forced)),
            (None, None, Some(g)) => Some(
                div().flex_none().w(px(16.)).flex().justify_center().text_size(px(crate::tokens::Text::Body.size_px())).text_color(glyph_color.hsla()).child(g).into_any_element(),
            ),
            (None, None, None) => kind.map(|k| div().flex_none().size(px(6.)).bg(p.kind(k).hsla()).into_any_element()),
        })
        .child(title_element(title.clone(), match_range, italic))
        .children(tag.map(|t| {
            let pill = div()
                .flex_none()
                .h(px(18.))
                .px(px(5.))
                .flex()
                .items_center()
                .rounded(Radius::Xs.px())
                .text_color(p.muted.hsla())
                .text_size(px(crate::tokens::Text::Caption.size_px()))
                .child(t);
            if look.forced { pill.border_1().border_color(p.border_strong.hsla()) } else { pill.bg(look.neutral) }
        }))
        .children(suffix.map(|s| div().flex_none().max_w(px(140.)).truncate().text_size(px(crate::tokens::Text::Caption.size_px())).text_color(faint.hsla()).child(s)))
        .children(subtitle.map(|s| div().min_w_0().truncate().text_color(faint.hsla()).child(s)))
}

/// An item's title in the data face. It gives way first (an ellipsis), so the cells to its right always stay on
/// screen; the matched part, when there is one, is drawn bold and underlined.
fn title_element(title: SharedString, match_range: Option<Range<usize>>, italic: bool) -> gpui_kit::Div {
    let mut el = div().min_w_0().truncate().font_family(Text::Mono.family()).text_size(px(crate::tokens::Text::Mono.size_px()));
    if italic {
        el = el.italic();
    }
    let matched = match_range.filter(|r| r.start < r.end && title.get(r.clone()).is_some());
    match matched {
        Some(range) => el.font_weight(gpui_kit::FontWeight::NORMAL).child(StyledText::new(title).with_highlights([(
            range,
            HighlightStyle {
                font_weight: Some(gpui_kit::FontWeight::BOLD),
                underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
                ..Default::default()
            },
        )])),
        None => el.font_weight(gpui_kit::FontWeight::MEDIUM).child(title),
    }
}

fn render_cell(cell: Cell, cx: &App) -> AnyElement {
    let p = Theme::get(cx).palette;
    match cell {
        Cell::Empty => div().into_any_element(),
        Cell::Text { text, fg, mono } => {
            let mut d = div().truncate().text_color(p.fg(fg).hsla());
            if mono {
                d = d.font_family(Text::Mono.family()).text_size(px(crate::tokens::Text::MonoSmall.size_px()));
            }
            d.child(text).into_any_element()
        }
        Cell::Badge { text, intent } => {
            let mut b = Badge::new(text);
            if let Some(i) = intent {
                b = b.intent(i);
            }
            div().flex().child(b).into_any_element()
        }
        Cell::Status { text, intent } => {
            let color = intent.map(|i| p.intent(i)).unwrap_or(p.subtle);
            div()
                .flex()
                .items_center()
                .gap(Space::S1_5.px())
                .text_color(if intent.is_some() { color.hsla() } else { p.subtle.hsla() })
                .children(intent.map(|i| {
                    // Each outcome has its own shape as well as its colour.
                    let icon = match i {
                        Intent::Danger => Some(Icon::Error),
                        Intent::Caution => Some(Icon::Warning),
                        Intent::Positive => Some(Icon::CircleCheck),
                        _ => None,
                    };
                    crate::controls::state_mark(icon, color.hsla())
                }))
                .child(text)
                .into_any_element()
        }
    }
}

/// How deep a row sits: a group's or node's own depth; the old item and check rows sit one level in.
fn row_depth(row: &TreeRow) -> u8 {
    match row {
        TreeRow::Group(g) => g.depth,
        TreeRow::Node(n) => n.depth,
        TreeRow::Header { .. } => 0,
        TreeRow::Item { .. } | TreeRow::Check { .. } => 1,
    }
}

fn is_group_row(row: &TreeRow) -> bool {
    matches!(row, TreeRow::Group(_) | TreeRow::Header { .. })
}

/// The tree's keys (the component contract: keyboard is part of the component). A cursor kept in the tree's state
/// moves with the arrows, Home/End and the page keys; items it lands on are selected; Right/Left unfold, fold or step
/// out to the group; Enter activates an item or folds a group.
fn keyboard<S: TreeSource>(
    source: Entity<S>,
    handler: Option<TreeHandler>,
    cursor: Entity<Option<usize>>,
    by_keys: Entity<bool>,
    scroll: UniformListScrollHandle,
    row_height: f32,
) -> impl Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event: &gpui_kit::KeyDownEvent, window: &mut Window, cx: &mut App| {
        let k = &event.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        let step = |e: TreeEvent, window: &mut Window, cx: &mut App| {
            if let Some(h) = &handler {
                h(e, window, cx);
            }
        };
        let count = source.read(cx).row_count();
        if count == 0 {
            return;
        }
        let at = cursor.read(cx).filter(|&c| c < count).or_else(|| {
            let src = source.read(cx);
            (0..count).find(|&i| matches!(src.row(i, cx), Some(TreeRow::Node(n)) if n.selected)
                || matches!(src.row(i, cx), Some(TreeRow::Item { selected: true, .. })))
        });
        let page = crate::list::rows_per_page(&scroll, row_height).max(1);
        let target = match k.key.as_str() {
            "down" => Some(at.map_or(0, |a| (a + 1).min(count - 1))),
            "up" => Some(at.map_or(0, |a| a.saturating_sub(1))),
            "home" => Some(0),
            "end" => Some(count - 1),
            "pagedown" => Some(at.map_or(0, |a| (a + page).min(count - 1))),
            "pageup" => Some(at.map_or(0, |a| a.saturating_sub(page))),
            "space" => {
                let Some(index) = at else { return };
                let row = source.read(cx).row(index, cx);
                if let Some(TreeRow::Check { checked, .. }) = row {
                    cx.stop_propagation();
                    return step(TreeEvent::Check { index, checked: !checked }, window, cx);
                }
                if !matches!(row, Some(TreeRow::Node(n)) if n.selection_box && n.selection_locked.is_none()) {
                    return;
                }
                step(TreeEvent::Select { index, toggle: true, range: false }, window, cx);
                None
            }
            "right" | "left" | "enter" => {
                let Some(a) = at else { return };
                let row = source.read(cx).row(a, cx);
                let (is_group, collapsed) = match &row {
                    Some(TreeRow::Group(g)) => (true, g.collapsed),
                    Some(TreeRow::Header { collapsed, .. }) => (true, *collapsed),
                    _ => (false, false),
                };
                // An item with items under it folds with Left and unfolds with Right as a group does; Enter still opens it.
                let holder = match &row {
                    Some(TreeRow::Node(n)) => n.chevron,
                    _ => None,
                };
                match k.key.as_str() {
                    "right" if holder == Some(true) => {
                        step(TreeEvent::ToggleGroup { index: a }, window, cx);
                        None
                    }
                    "left" if holder == Some(false) => {
                        step(TreeEvent::ToggleGroup { index: a }, window, cx);
                        None
                    }
                    "enter" if is_group => {
                        step(TreeEvent::ToggleGroup { index: a }, window, cx);
                        None
                    }
                    "enter" => {
                        step(TreeEvent::Activate { index: a }, window, cx);
                        None
                    }
                    "right" if is_group && collapsed => {
                        step(TreeEvent::ToggleGroup { index: a }, window, cx);
                        None
                    }
                    "right" => Some((a + 1).min(count - 1)),
                    "left" if is_group && !collapsed => {
                        step(TreeEvent::ToggleGroup { index: a }, window, cx);
                        None
                    }
                    _ => {
                        // Left on a row: step out to the group it sits in, or to the item it is nested under.
                        let depth = row.as_ref().map_or(0, row_depth);
                        let src = source.read(cx);
                        (0..a).rev().find(|&i| {
                            src.row(i, cx).is_some_and(|r| {
                                let parent = is_group_row(&r) || (depth > 0 && matches!(&r, TreeRow::Node(_)));
                                parent && (depth == 0 || row_depth(&r) < depth)
                            })
                        })
                    }
                }
            }
            _ => return,
        };
        cx.stop_propagation();
        let Some(mut t) = target else { return };
        // A section heading is a caption, not a place: the cursor steps over it in the direction it was going.
        let forward = !matches!(k.key.as_str(), "up" | "pageup" | "left" | "end");
        while source.read(cx).row(t, cx).is_some_and(|r| matches!(&r, TreeRow::Group(g) if g.heading)) {
            let next = if forward { t + 1 } else { t.wrapping_sub(1) };
            if next >= count {
                return;
            }
            t = next;
        }
        cursor.update(cx, |c, _| *c = Some(t));
        by_keys.update(cx, |b, _| *b = true);
        scroll.scroll_to_item(t, gpui_kit::ScrollStrategy::Center);
        let is_item = source.read(cx).row(t, cx).is_some_and(|r| !is_group_row(&r) && !matches!(r, TreeRow::Check { .. }));
        if is_item {
            step(TreeEvent::Select { index: t, toggle: false, range: k.modifiers.shift }, window, cx);
        }
        window.refresh();
    }
}

/// Each drawn tree's focus handle by id, so `has_focus` works from an action handler, where keyed state can't be read.
#[derive(Default)]
struct TreeFocus(std::collections::HashMap<SharedString, gpui_kit::FocusHandle>);

impl gpui_kit::Global for TreeFocus {}

/// Whether keyboard focus is in the tree `id` (once it has been drawn): an app routes keys that act on the tree's
/// selection by it.
pub fn has_focus(id: impl Into<SharedString>, window: &Window, cx: &App) -> bool {
    let id: SharedString = id.into();
    cx.try_global::<TreeFocus>().and_then(|g| g.0.get(&id)).is_some_and(|h| h.contains_focused(window, cx))
}

/// Moves keyboard focus into the tree `id` once it has been drawn (a search box's Down, AP-BRW). Its next arrow key
/// starts from the selected row, or from the top.
pub fn focus_tree(id: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    let id: SharedString = id.into();
    if let Some(handle) = cx.try_global::<TreeFocus>().and_then(|g| g.0.get(&id)).cloned() {
        handle.focus(window, cx);
    }
}
