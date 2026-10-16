//! L3 `TreeTable`: a virtualised list of group headers, item rows with columns, and checkbox child rows.
//! Blackbird's project tree (maps and mods, mod zones as checkboxes) and Apex's Explorer use it.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, ElementId, Entity, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput,
    point, HighlightStyle, InteractiveElement, IntoElement, Modifiers, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, StyledText, TestSupportExt, UnderlineStyle, UniformListScrollHandle, Window, div, px,
    uniform_list,
};

use crate::focus::FocusRing as _;
use crate::controls::Badge;
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::theme::{Fg, Intent, Kind, Palette, Theme};
use crate::tokens::{Space, Text};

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
    Check { key: SharedString, label: SharedString, checked: bool },
    /// An item with everything `Item` has plus nesting, a suffix, a kind dot and a match highlight.
    Node(TreeNode),
    /// A heading that can nest under another (GDT, then type groups).
    Group(TreeGroup),
}

/// The pixels each nesting level indents a row.
pub const INDENT: f32 = 24.0;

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
    /// The category dot before the title.
    pub kind: Option<Kind>,
    /// Nesting level; each level indents 24 px.
    pub depth: u8,
    /// The part of `title` (a byte range) that matched the search, drawn bold and underlined.
    pub match_range: Option<Range<usize>>,
    pub cells: Vec<Cell>,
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
    pub fn favourite(mut self, favourite: bool) -> Self {
        self.favourite = favourite;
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
}

/// A heading row: a chevron, a label, and an optional count.
#[derive(Clone, Debug, Default)]
pub struct TreeGroup {
    pub label: SharedString,
    pub count: Option<usize>,
    pub collapsed: bool,
    /// Nesting level; each level indents 24 px.
    pub depth: u8,
    /// Shown on hover when the label is shortened (a GDT's file name without folder or extension).
    pub tooltip: Option<SharedString>,
}

impl TreeGroup {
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
}

impl<S: TreeSource> TreeTable<S> {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        source: &Entity<S>,
        scroll: &UniformListScrollHandle,
        columns: Columns,
    ) -> Self {
        TreeTable { id: id.into(), label: label.into(), source: source.clone(), scroll: scroll.clone(), columns, on_event: None }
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
        // Where the selected row was last drawn, for Shift+F10 and the Menu key.
        let anchor: Entity<Option<Bounds<Pixels>>> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-anchor", self.id))), cx, |_, _| None);
        let anchor_for_rows = anchor.clone();
        let p = Theme::get(cx).palette;
        let (size, line, _, face) = Text::Body.metrics();
        let count = self.source.read(cx).row_count();
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(26.))
            .px(px(12.))
            .gap(px(8.))
            .border_b_1()
            .border_color(p.border.hsla())
            .text_size(px(11.5))
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(p.subtle.hsla())
            .child(div().flex_1().min_w_0().child(self.columns.first.clone()))
            .children(self.columns.rest.iter().map(|(name, width)| div().flex_none().w(px(*width)).child(name.clone())));
        let entity = self.source.clone();
        let handler = self.on_event.clone();
        let widths: Rc<Vec<f32>> = Rc::new(self.columns.rest.iter().map(|(_, w)| *w).collect());
        let list_id = SharedString::from(format!("{}-rows", self.id));
        div()
            .id(self.id)
            .role(Role::Tree)
            .aria_label(self.label)
            .test_support()
            // One tab stop for the whole tree; the arrows, Home, End and the page keys move within it.
            .track_focus(&focus)
            .focus_ring(cx)
            // The keyboard's right-click (BB-WIN-07): the selected row's menu opens where a right-click on it would.
            .on_key_down(move |event, window, cx| {
                let k = &event.keystroke;
                let menu_key = (k.key == "f10" && k.modifiers.shift && !k.modifiers.control && !k.modifiers.alt)
                    || (k.key == "menu" && !k.modifiers.modified());
                if !menu_key {
                    return;
                }
                let Some(row) = *anchor.read(cx) else { return };
                cx.stop_propagation();
                let at = point(row.left() + px(40.), row.center().y);
                window.defer(cx, move |window, cx| {
                    let (button, modifiers) = (MouseButton::Right, Modifiers::default());
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers, click_count: 1, first_mouse: false }),
                        cx,
                    );
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers, click_count: 1 }), cx);
                });
            })
                        .size_full()
            .flex()
            .flex_col()
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(p.fg.hsla())
            .child(header)
            .child(crate::list::with_scrollbar(
                uniform_list(list_id, count, move |range, _, cx| {
                    let rows: Vec<(usize, TreeRow, Vec<MenuEntry>)> = {
                        let source = entity.read(cx);
                        range
                            .filter_map(|i| {
                                let row = source.row(i, cx)?;
                                let menu = matches!(row, TreeRow::Item { .. } | TreeRow::Node(_)).then(|| source.context_menu(i, cx)).unwrap_or_default();
                                Some((i, row, menu))
                            })
                            .collect()
                    };
                    rows.into_iter()
                        .map(|(i, row, menu)| render_row(i, row, menu, &widths, handler.clone(), &anchor_for_rows, cx))
                        .collect::<Vec<AnyElement>>()
                })
                .size_full()
                .track_scroll(&self.scroll),
                &self.scroll,
            ))
    }
}

/// A group's heading row ("Maps 3"), which folds the group.
fn header_row(index: usize, group: TreeGroup, p: &Palette) -> impl StatefulInteractiveElement + IntoElement + use<> {
    let TreeGroup { label, count, collapsed, depth, tooltip } = group;
    let mut el = div()
        .id(("header", index))
        .role(Role::RowHeader)
        .aria_label(label.clone())
        .aria_expanded(!collapsed)
        .test_support()
        .w_full()
        .h(px(28.))
        .pl(px(10. + INDENT * f32::from(depth)))
        .pr(px(10.))
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(p.muted.hsla())
        .child(div().flex_none().child(if collapsed { Icon::ChevronRight.xsmall() } else { Icon::ChevronDown.xsmall() }))
        .child(div().min_w_0().truncate().child(label))
        .children(count.map(|n| div().flex_none().font_weight(gpui_kit::FontWeight::NORMAL).text_color(p.subtle.hsla()).child(n.to_string())));
    if let Some(tip) = tooltip {
        el = el.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx));
    }
    el
}

fn render_row(
    index: usize,
    row: TreeRow,
    menu: Vec<MenuEntry>,
    widths: &[f32],
    handler: Option<TreeHandler>,
    anchor: &Entity<Option<Bounds<Pixels>>>,
    cx: &App,
) -> AnyElement {
    let p = Theme::get(cx).palette;
    let emit = move |event: TreeEvent| {
        let handler = handler.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            if let Some(h) = &handler {
                h(event, window, cx);
            }
        }
    };
    match row {
        TreeRow::Header { label, count, collapsed } => header_row(index, TreeGroup::new(label, collapsed).count(count), &p)
            .on_click(emit(TreeEvent::ToggleGroup { index }))
            .into_any_element(),
        TreeRow::Group(group) => header_row(index, group, &p).on_click(emit(TreeEvent::ToggleGroup { index })).into_any_element(),
        row @ (TreeRow::Item { .. } | TreeRow::Node(_)) => {
            let TreeNode { key, title, subtitle, suffix, favourite, selected, kind, depth, match_range, cells } = match row {
                TreeRow::Item { key, title, subtitle, favourite, selected, cells } => {
                    TreeNode { key, title, subtitle, favourite, selected, cells, ..Default::default() }
                }
                TreeRow::Node(node) => node,
                _ => return div().into_any_element(),
            };
            let first = first_column(&title, match_range, favourite, kind, suffix, subtitle, &p);
            let mut el = div()
                .id(SharedString::from(format!("p:{key}")))
                .role(Role::TreeItem)
                // Named by what it shows: a screen reader reads the title, not the app's key (the key is the id).
                .aria_label(title)
                .aria_selected(selected)
                .test_support()
                .w_full()
                .h(px(ROW_HEIGHT))
                .pl(px(10. + INDENT * f32::from(depth)))
                .pr(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                // The selection bar's 2 px is always there, so selecting a row doesn't shift its content.
                .border_l_2()
                .border_color(gpui_kit::transparent_black())
                .child(first)
                .children(cells.into_iter().zip(widths.iter()).map(|(cell, w)| div().flex_none().w(px(*w)).child(render_cell(cell, cx))));
            el = if selected {
                let anchor = anchor.clone();
                el.bg(p.accent.with_alpha(0.15).hsla())
                    .border_color(p.accent.hsla())
                    .on_prepaint(move |bounds, _, cx| anchor.update(cx, |a, _| *a = Some(bounds)))
            } else {
                el.hover(move |s| s.bg(p.hover.hsla()))
            };
            let handler_for_click = emit(TreeEvent::Select { index, toggle: false, range: false });
            let toggle = emit(TreeEvent::Select { index, toggle: true, range: false });
            let range = emit(TreeEvent::Select { index, toggle: false, range: true });
            let activate = emit(TreeEvent::Activate { index });
            let el = el.on_click(move |event, window, cx| {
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
            if menu.is_empty() {
                el.into_any_element()
            } else {
                let menu = Rc::new(menu);
                el.context_menu(move |m: PopupMenu, window, cx| crate::menu::fill_menu(m, &menu, window, cx)).into_any_element()
            }
        }
        TreeRow::Check { key, label, checked } => div()
            .id(SharedString::from(format!("z:{key}")))
            .w_full()
            .h(px(26.))
            .pl(px(38.))
            .flex()
            .items_center()
            .child(
                crate::controls::Checkbox::new(SharedString::from(format!("zc:{key}")), label, checked)
                    .mono()
                    .on_toggle({
                        let emit = emit(TreeEvent::Check { index, checked: !checked });
                        move |_, window, cx| emit(&ClickEvent::default(), window, cx)
                    }),
            )
            .into_any_element(),
    }
}

/// The first column of an item row: favourite star, kind dot, title, then the faint suffix and subtitle.
fn first_column(
    title: &SharedString,
    match_range: Option<Range<usize>>,
    favourite: bool,
    kind: Option<Kind>,
    suffix: Option<SharedString>,
    subtitle: Option<SharedString>,
    p: &Palette,
) -> gpui_kit::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .overflow_hidden()
        .children(favourite.then(|| div().flex_none().text_color(p.caution.hsla()).child(Icon::Star.xsmall())))
        .children(kind.map(|k| div().flex_none().size(px(6.)).rounded_full().bg(p.kind(k).hsla())))
        .child(title_element(title.clone(), match_range))
        .children(suffix.map(|s| div().flex_none().max_w(px(140.)).truncate().text_size(px(12.)).text_color(p.subtle.hsla()).child(s)))
        .children(subtitle.map(|s| div().min_w_0().truncate().text_color(p.subtle.hsla()).child(s)))
}

/// An item's title in the data face. It gives way first (an ellipsis), so the cells to its right always stay on
/// screen; the matched part, when there is one, is drawn bold and underlined.
fn title_element(title: SharedString, match_range: Option<Range<usize>>) -> gpui_kit::Div {
    let el = div().min_w_0().truncate().font_family(Text::Mono.family()).text_size(px(12.5));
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
                d = d.font_family(Text::Mono.family()).text_size(px(12.));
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
                .children(intent.map(|_| div().size(px(6.)).rounded_full().bg(color.hsla())))
                .child(text)
                .into_any_element()
        }
    }
}
