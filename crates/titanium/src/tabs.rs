//! L3 `TabStrip`: the editor tabs along the top of Apex's document area (AP-EDT-02, 05, 36, 38, 40).
//!
//! The app owns the tab list and which one is selected; the strip draws them and reports what the user did as
//! [`TabEvent`]s. It lays tabs out as one contiguous run that always contains the selected tab and slides only as
//! far as needed, with one button for the tabs that don't fit.

use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::dock::{DragPanel, TabGroupContext};
use gpui_kit::prelude::FluentBuilder as _;
use crate::menu_view::{ContextMenuExt as _, MenuView};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Bounds, DismissEvent, ElementId, Entity, Font, Global, KeyDownEvent, FontStyle, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, TestSupportExt, TextRun, Window, anchored, deferred, div, point, px,
};

use crate::icon::Icon;
use crate::menu::{MenuButton, MenuEntry};
use crate::theme::{Kind, Palette, Theme};
use crate::tokens::{ControlSize, Radius, Text};

/// A tab title is shown whole up to this many characters, then trimmed in the middle (AP-EDT-05).
pub const TITLE_LIMIT: usize = 26;
/// The widest a tab gets, in px: room for a title trimmed to [`TITLE_LIMIT`] characters with its glyph, marks and
/// close button, so a trimmed title is never cut a second time ("t7_loot_melee…......").
const MAX_TAB: f32 = 264.0;
const HEIGHT: f32 = 32.0;

/// A title as the tab shows it: past 26 characters, the first 13, "…" and the last 12, so both ends of a long
/// asset name stay readable.
pub fn middle_trim(title: &str) -> String {
    let count = title.chars().count();
    if count <= TITLE_LIMIT {
        return title.to_string();
    }
    let head: String = title.chars().take(13).collect();
    let tail: String = title.chars().skip(count - 12).collect();
    format!("{head}\u{2026}{tail}")
}

/// One tab. The title is the whole name; the strip trims it for display and shows the full name as the tooltip.
#[derive(Clone)]
pub struct Tab {
    title: SharedString,
    kind: Option<Kind>,
    glyph: Option<SharedString>,
    icon: Option<Icon>,
    code: Option<SharedString>,
    preview: bool,
    /// A shipped asset (Apex's stock assets): its title is italic and the tab is never replaced by a preview.
    stock: bool,
    changed: bool,
    problems: usize,
    menu: Vec<MenuEntry>,
    closable: bool,
}

impl Tab {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Tab { title: title.into(), kind: None, glyph: None, icon: None, code: None, preview: false, stock: false, changed: false, problems: 0, menu: Vec::new(), closable: true }
    }
    /// The category dot before the title (an asset's kind).
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = Some(kind);
        self
    }
    /// A 13 px type glyph before the title, in the kind's colour; it replaces the kind's dot.
    pub fn glyph(mut self, glyph: impl Into<SharedString>) -> Self {
        self.glyph = Some(glyph.into());
        self
    }
    /// A 14 px icon before the title, in the kind's colour when there is one; it replaces the kind's dot and wins over
    /// a code tile or glyph.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    /// A 2-character micro-code tile before the title, in the kind's colour when there is one; wins over a glyph when
    /// no icon is set.
    pub fn code(mut self, code: impl Into<SharedString>) -> Self {
        self.code = Some(code.into());
        self
    }
    /// A preview tab: its title is italic, and the next preview replaces it.
    pub fn preview(mut self, preview: bool) -> Self {
        self.preview = preview;
        self
    }
    /// A shipped, read-only asset: an italic title, styled apart from a preview tab.
    pub fn stock(mut self, stock: bool) -> Self {
        self.stock = stock;
        self
    }
    /// Edited this session: shows the amber dot.
    pub fn changed(mut self, changed: bool) -> Self {
        self.changed = changed;
        self
    }
    /// How many problems the asset has; any at all shows the warning glyph.
    pub fn problems(mut self, count: usize) -> Self {
        self.problems = count;
        self
    }
    /// The right-click (and Menu key) items for this tab: Close, Close other tabs, Reveal in Explorer.
    pub fn menu(mut self, entries: Vec<MenuEntry>) -> Self {
        self.menu = entries;
        self
    }
    /// Whether the tab has a close mark (and closes on a middle-click). A dock pane that may not close has none.
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }
    /// The title, as given.
    pub fn title(&self) -> &SharedString {
        &self.title
    }
    /// `entries` after the tab's own menu, set apart by a separator when it has one (the dock's Float and Close).
    pub(crate) fn more_menu(mut self, entries: Vec<MenuEntry>) -> Self {
        if !self.menu.is_empty() && !entries.is_empty() {
            self.menu.push(MenuEntry::Separator);
        }
        self.menu.extend(entries);
        self
    }
}

/// What the user did on the strip. The index is into the tabs the app passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabEvent {
    /// A tab was chosen: a click, an arrow key, Enter or Space, or its row in the overflow menu.
    Select(usize),
    /// ✕ or a middle-click. The app decides what happens next (Apex: the right neighbour, else the left).
    Close(usize),
    /// A double-click: keep the tab open, as VS Code does with its preview tab (it was selected by the first click).
    Keep(usize),
    /// The context menu opened on this tab (right-click, Menu key or Shift+F10), so the app can aim "Close other
    /// tabs" and the like at it.
    Menu(usize),
}

type TabHandler = Rc<dyn Fn(TabEvent, &mut Window, &mut App)>;
type DropHandler = Rc<dyn Fn(TabDrag, usize, &mut Window, &mut App)>;

/// How a strip's tabs move: between strips the app listens to ([`TabStrip::on_drop`]), or between the tab groups of a
/// `titanium::dock`, where base's dock does the moving.
#[derive(Clone)]
enum Moves {
    Strip(DropHandler),
    Dock(Rc<DockMoves>),
}

/// A dock tab group's side of a strip: the group (it takes the drops) and each tab's drag, `None` for one that can't
/// leave its group.
pub(crate) struct DockMoves {
    pub group: TabGroupContext,
    pub drags: Vec<Option<DragPanel>>,
}

/// A tab being dragged: which strip it came from and where in it. Any strip with [`TabStrip::on_drop`] set accepts
/// it, so tabs move between strips (a dock's areas) and the app decides what a drop on each means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabDrag {
    /// The id the source strip was made with.
    pub strip: SharedString,
    /// The tab's index in that strip.
    pub index: usize,
    /// The tab's title, drawn under the pointer while dragging.
    pub title: SharedString,
}

/// What is drawn under the pointer while a tab is dragged: the title on a small chip lifted off the bench.
struct TabGhost(SharedString);

impl Render for TabGhost {
    fn render(&mut self, _: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        use crate::elevation::Elevate as _;
        let p = Theme::get(cx).palette;
        div()
            .px(px(PAD_LEFT))
            .h(ControlSize::Default.height())
            .flex()
            .items_center()
            .elevated(crate::elevation::Elevation::Popover, cx)
            .text_color(p.fg.hsla())
            .text_size(px(Text::Body.size_px()))
            .child(self.0.clone())
    }
}

/// The editor tabs.
///
/// Keys: the strip is one tab stop. Left and Right select the previous and next tab, Home and End the first and
/// last, Enter and Space select the focused tab again (so the app can move focus into the editor), Menu or
/// Shift+F10 opens the tab's menu. Closing is Ctrl+W, which is the app's command.
///
/// # Use when
/// Open documents side by side with one active (Apex's asset editors).
/// # Don't use when
/// Switching between a few views of the same data: use `Segmented`.
/// # Example
/// ```ignore
/// TabStrip::new("tabs", "Open assets", tabs, selected).on_event(|event, window, cx| …)
/// ```
#[derive(IntoElement)]
pub struct TabStrip {
    id: SharedString,
    label: SharedString,
    tabs: Vec<Tab>,
    selected: usize,
    on_event: Option<TabHandler>,
    moves: Option<Moves>,
    height: Option<f32>,
}

impl TabStrip {
    /// `label` names the strip for accessibility ("Open assets").
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, tabs: Vec<Tab>, selected: usize) -> Self {
        TabStrip { id: id.into(), label: label.into(), tabs, selected, on_event: None, moves: None, height: None }
    }
    /// The strip's height (default its own 34 px): the bar it sits in, so its tabs are cells of that bar top to bottom.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }
    /// Kept for callers written against the old overflow menu, which listed only the hidden tabs in this order. The
    /// list now shows every tab in strip order (AP-SHELL-16), so this changes nothing.
    #[deprecated(note = "the overflow list shows every tab in strip order")]
    pub fn overflow_order(self, _order: Vec<usize>) -> Self {
        self
    }
    pub fn on_event(mut self, handler: impl Fn(TabEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_event = Some(Rc::new(handler));
        self
    }
    /// Makes the tabs draggable and the strip a drop target: a tab released on another tab calls `handler` with the
    /// tab dragged and that tab's index (insert before it); released on the strip's empty part, with the tab count
    /// (append). The strip changes nothing itself; the app moves the tab and redraws. A strip without this neither
    /// drags nor accepts drops.
    pub fn on_drop(mut self, handler: impl Fn(TabDrag, usize, &mut Window, &mut App) + 'static) -> Self {
        self.moves = Some(Moves::Strip(Rc::new(handler)));
        self
    }
    /// The strip of a dock's tab group: tabs drag as base's `DragPanel` and drops go to the group.
    pub(crate) fn dock(mut self, moves: DockMoves) -> Self {
        self.moves = Some(Moves::Dock(Rc::new(moves)));
        self
    }
}

/// Which tabs are drawn, and how many are hidden on each side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub start: usize,
    pub end: usize,
    pub hidden_left: usize,
    pub hidden_right: usize,
}

/// One contiguous run of tabs that contains `selected`, within `width` px (less `button` px when some tabs are
/// hidden). It starts where the last run did and slides only as far as it must: right when the selected tab is
/// beyond the end, left when it is before the start. Once it reaches the last tab, spare room pulls it back left.
pub(crate) fn plan(widths: &[f32], selected: usize, start: usize, width: f32, button: f32) -> Run {
    let n = widths.len();
    let all = Run { start: 0, end: n, hidden_left: 0, hidden_right: 0 };
    if n == 0 || width <= 0.0 || widths.iter().sum::<f32>() <= width {
        return all;
    }
    let selected = selected.min(n - 1);
    let room = (width - button).max(0.0);
    let mut a = start.min(selected);
    let (mut end, mut sum);
    loop {
        sum = 0.0;
        end = a;
        while end < n && sum + widths[end] <= room {
            sum += widths[end];
            end += 1;
        }
        if end > selected || a >= selected {
            break;
        }
        a += 1;
    }
    if end <= selected {
        // Even alone the selected tab is wider than the room; it is drawn, clipped.
        end = selected + 1;
        sum = widths[selected];
    }
    if end == n {
        while a > 0 && sum + widths[a - 1] <= room {
            a -= 1;
            sum += widths[a];
        }
    }
    Run { start: a, end, hidden_left: a, hidden_right: n - end }
}

/// "N more ›", "‹ N more", or "‹ a · b ›" when tabs are hidden on both sides.
pub(crate) fn overflow_label(left: usize, right: usize) -> String {
    match (left, right) {
        (0, r) => format!("{r} more \u{203A}"),
        (l, 0) => format!("\u{2039} {l} more"),
        (l, r) => format!("\u{2039} {l} \u{00B7} {r} \u{203A}"),
    }
}

#[derive(Default)]
struct StripState {
    /// Where the visible run began last frame.
    start: usize,
    /// The strip's inner width in px, as last painted (0 until the first paint).
    width: f32,
    /// The list of every tab, open from `show_all` (Ctrl+Shift+A) with no button to click.
    popup: Option<Entity<MenuView>>,
    _dismissed: Option<Subscription>,
}

/// The strips asked to open their tab list; each takes its request as it next draws.
#[derive(Default)]
struct ShowAllRequests(std::collections::HashSet<String>);

impl Global for ShowAllRequests {}

/// Opens strip `strip`'s list of every tab, as its overflow button does, whether or not any tab is hidden (Show all
/// tabs, Ctrl+Shift+A; AP-CMD-35). The list hangs from the strip's right end.
pub fn show_all(strip: &str, window: &mut Window, cx: &mut App) {
    cx.default_global::<ShowAllRequests>().0.insert(strip.to_owned());
    window.refresh();
}

fn measure(window: &Window, text: &str, size: f32, weight: FontWeight, italic: bool) -> f32 {
    let font = Font {
        family: Text::Body.family().into(),
        features: Default::default(),
        fallbacks: None,
        weight,
        style: if italic { FontStyle::Italic } else { FontStyle::Normal },
    };
    let run = TextRun { len: text.len(), font, color: gpui_kit::transparent_black(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().layout_line(text, px(size), &[run], None).width)
}

const PAD_LEFT: f32 = 10.0;
const PAD_RIGHT: f32 = 4.0;
const GAP: f32 = 6.0;
const DOT: f32 = 6.0;
const GLYPH: f32 = 14.0;
const TYPE_GLYPH: f32 = 13.0;
const CLOSE: f32 = 24.0;

/// A tab's width: its parts plus the title as drawn, never more than `MAX_TAB`.
fn tab_width(window: &Window, tab: &Tab, shown: &str) -> f32 {
    let mut w = PAD_LEFT + PAD_RIGHT + 1.0 + if tab.closable { GAP + CLOSE } else { 0.0 };
    if tab.icon.is_some() {
        w += GLYPH + GAP;
    } else if tab.glyph.is_some() {
        w += TYPE_GLYPH + GAP;
    } else if tab.kind.is_some() {
        w += DOT + GAP;
    }
    if tab.changed || tab.closable {
        w += GAP + DOT;
    }
    if tab.problems > 0 {
        w += GAP + GLYPH;
    }
    // Editing pins a preview tab, changing its title from italic to roman. Account for the
    // different advances in both faces before it is pinned, even for a short title.
    let title = |italic| measure(window, shown, Text::Body.size_px(), FontWeight::NORMAL, italic);
    let advance = if tab.preview || tab.closable { title(false).max(title(true)) } else { title(tab.stock) };
    (w + advance + 1.0).min(MAX_TAB)
}

impl RenderOnce for TabStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let strip_height = self.height.unwrap_or(HEIGHT + 2.);
        let focus = crate::focus::handle(&ElementId::from(self.id.clone()), true, window, cx);
        let state: Entity<StripState> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-state", self.id))), cx, |_, _| StripState::default());
        // Where the selected tab was last drawn, for Shift+F10 and the Menu key.
        let anchor: Entity<Option<Bounds<Pixels>>> =
            window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-anchor", self.id))), cx, |_, _| None);
        let p = Theme::get(cx).palette;
        let count = self.tabs.len();
        let selected = self.selected.min(count.saturating_sub(1));
        let handler = self.on_event.clone();
        let emit = move |event: TabEvent, window: &mut Window, cx: &mut App| {
            if let Some(h) = &handler {
                h(event, window, cx);
            }
        };

        let shown: Vec<String> = self.tabs.iter().map(|t| middle_trim(&t.title)).collect();
        let widths: Vec<f32> = self.tabs.iter().zip(&shown).map(|(t, s)| tab_width(window, t, s)).collect();
        let reserve = measure(window, &overflow_label(count, count), 12.0, FontWeight::NORMAL, false) + 24.0;
        let (start, width) = {
            let s = state.read(cx);
            (s.start, s.width)
        };
        let run = plan(&widths, selected, start, width, reserve);
        if run.start != start {
            state.update(cx, |s, _| s.start = run.start);
        }

        // The keyboard is on the strip: the selected tab shows its close mark, as a hovered one does (AP-SHELL-14).
        let strip_focused = focus.is_focused(window);
        let look = Look::new(cx);
        let tabs: Vec<AnyElement> = self
            .tabs
            .iter()
            .enumerate()
            .skip(run.start)
            .take(run.end - run.start)
            .map(|(i, tab)| {
                draw_tab(
                    DrawTab {
                        index: i,
                        tab,
                        shown: &shown[i],
                        selected: i == selected,
                        focused: i == selected && strip_focused,
                        // The tab before the selected one leaves the line between them to the selected tab's own edge.
                        separator: i != selected && i + 1 != selected,
                        first: i == run.start,
                        width: widths[i],
                        strip: &self.id,
                        anchor: &anchor,
                        drop: self.moves.as_ref(),
                    },
                    &look,
                    &p,
                    emit.clone(),
                )
            })
            .collect();

        let entries = list_entries(&self.tabs, selected, run, &emit);
        if cx.default_global::<ShowAllRequests>().0.remove(&*self.id) && count > 0 {
            let shown = entries.clone();
            let popup = MenuView::open(Rc::new(shown), None, None, window, cx);
            let dismissed = window.subscribe(&popup, cx, {
                let state = state.downgrade();
                move |_, _: &DismissEvent, window, cx| {
                    let state = state.clone();
                    window.defer(cx, move |_, cx| {
                        _ = state.update(cx, |s, cx| {
                            s.popup = None;
                            s._dismissed = None;
                            cx.notify();
                        });
                    });
                }
            });
            state.update(cx, |s, _| {
                s.popup = Some(popup);
                s._dismissed = Some(dismissed);
            });
        }
        let popup = state.read(cx).popup.clone();
        let more = (run.hidden_left + run.hidden_right > 0).then(|| overflow_button(&self.id, entries, run));
        let more_on_left = run.hidden_right == 0;
        // `occlude`: the strip usually sits in a window-drag region (Apex's top row). Without it Windows' hit test sees
        // the caption behind the tab, takes the press for a window drag, and the click never arrives.
        let more = more.map(|m| div().flex_none().px(px(4.)).occlude().child(m));
        let (more_left, more_right) = if more_on_left { (more, None) } else { (None, more) };

        let state_for_width = state.clone();
        let anchor_for_menu = anchor.clone();
        let keys_emit = emit.clone();
        let run_focus = focus.clone();
        let append = self.moves.clone();
        // The ring is drawn over the strip rather than as its border: a border would hold the tabs 1 px off the strip's
        // foot, and the selected tab must reach it to cover the hairline there.
        let ring = (strip_focused && window.last_input_was_keyboard()).then(|| {
            div().absolute().inset_0().border_1().border_color(p.accent.hsla())
        });
        let strip = div()
            .id(self.id)
            .role(Role::TabList)
            .aria_label(self.label)
            .test_support()
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(px(strip_height))
            .overflow_hidden()
            // The strip sits a step below the card it heads; the selected tab is the card's own colour, so it reads as
            // the top of the editor under it.
            .bg(p.base.hsla())
            // The hairline along the foot, under everything: the selected tab covers its stretch of it, so the tab and
            // the editor below are one surface.
            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(look.rim))
            .on_prepaint(move |bounds, _, cx| {
                let inner = f32::from(bounds.size.width);
                state_for_width.update(cx, |s, cx| {
                    if (s.width - inner).abs() > 0.5 {
                        s.width = inner;
                        cx.notify();
                    }
                });
            })
            .on_key_down(move |event, window, cx| handle_keys(event, selected, count, &anchor_for_menu, &keys_emit, window, cx))
            .when_some(append, |s, moves| match moves {
                Moves::Strip(drop) => s.on_drop::<TabDrag>(move |d, window, cx| drop(d.clone(), count, window, cx)),
                Moves::Dock(dock) if dock.group.is_droppable() => s.on_drop::<DragPanel>(move |d, window, cx| {
                    // Past its own group's last tab a tab goes last; from elsewhere it is appended.
                    let ix = (d.source() == dock.group.node()).then(|| count.saturating_sub(1));
                    dock.group.drop_panel(d.clone(), ix, true, window, cx);
                }),
                Moves::Dock(_) => s,
            })
            .children(more_left)
            // The run occludes the strip behind it, so the strip's own focus-on-press never sees a press on a tab:
            // give it the keyboard here.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h_full()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| run_focus.focus(window, cx))
                    .children(tabs),
            )
            .children(more_right)
            .children(ring);
        // The list opened by Show all tabs hangs from the strip's right end.
        let list = popup.map(|popup| {
            div().absolute().top(px(strip_height - 2.)).right(px(8.)).child(deferred(
                anchored().anchor(Anchor::TopRight).snap_to_window_with_margin(px(8.)).child(div().occlude().top_1().child(popup)),
            ))
        });
        div().relative().flex_none().w_full().child(strip).children(list)
    }
}

/// Every tab in strip order (the overflow button's list and Show all tabs'): the ones hidden to the left, the ones in
/// view and the ones hidden to the right, each group set apart by a separator, a hidden one marked ‹ or ›, the
/// selected tab checked (AP-SHELL-16, AP-EDT-40).
fn list_entries(tabs: &[Tab], selected: usize, run: Run, emit: &(impl Fn(TabEvent, &mut Window, &mut App) + Clone + 'static)) -> Vec<MenuEntry> {
    let mut entries = Vec::with_capacity(tabs.len() + 2);
    for (i, tab) in tabs.iter().enumerate() {
        if (i == run.start && run.hidden_left > 0) || (i == run.end && run.hidden_right > 0) {
            entries.push(MenuEntry::Separator);
        }
        let mark = if i < run.start {
            "\u{2039}  "
        } else if i >= run.end {
            "\u{203A}  "
        } else {
            ""
        };
        let emit = emit.clone();
        entries.push(
            MenuEntry::item(format!("{mark}{}", tab.title), move |window, cx| emit(TabEvent::Select(i), window, cx)).checked(i == selected),
        );
    }
    entries
}

/// The button for the tabs that don't fit, named as the C# names it: "3 tabs hidden to the right".
fn overflow_button(strip: &SharedString, entries: Vec<MenuEntry>, run: Run) -> MenuButton {
    let tabs = |n: usize| if n == 1 { "1 tab".to_owned() } else { format!("{n} tabs") };
    let name = match (run.hidden_left, run.hidden_right) {
        (0, r) => format!("{} hidden to the right", tabs(r)),
        (l, 0) => format!("{} hidden to the left", tabs(l)),
        (l, r) => format!("{} hidden to the left, {r} to the right", tabs(l)),
    };
    MenuButton::new(SharedString::from(format!("{strip}-more")), overflow_label(run.hidden_left, run.hidden_right), entries)
        .plain()
        .size(ControlSize::Compact)
        .accessible_name(name)
}

/// The strip's keys, with the selected tab as the focus: arrows, Home and End select; Enter and Space select
/// again; the Menu key and Shift+F10 open the selected tab's menu where a right-click on it would.
fn handle_keys(
    event: &KeyDownEvent,
    selected: usize,
    count: usize,
    anchor: &Entity<Option<Bounds<Pixels>>>,
    emit: &impl Fn(TabEvent, &mut Window, &mut App),
    window: &mut Window,
    cx: &mut App,
) {
    let k = &event.keystroke;
    if crate::menu::is_menu_key(k) {
        let Some(tab) = *anchor.read(cx) else { return };
        cx.stop_propagation();
        emit(TabEvent::Menu(selected), window, cx);
        crate::menu::right_click_at(point(tab.left() + px(40.), tab.center().y), window, cx);
        return;
    }
    if k.modifiers.modified() || count == 0 {
        return;
    }
    let target = match k.key.as_str() {
        "left" => selected.checked_sub(1),
        "right" => (selected + 1 < count).then_some(selected + 1),
        "home" => Some(0),
        "end" => Some(count - 1),
        "enter" | "space" if !event.is_held => Some(selected),
        _ => return,
    };
    cx.stop_propagation();
    if let Some(target) = target {
        emit(TabEvent::Select(target), window, cx);
    }
}

struct DrawTab<'a> {
    index: usize,
    tab: &'a Tab,
    shown: &'a str,
    selected: bool,
    focused: bool,
    /// A short hairline at the right end: between two tabs that aren't selected.
    separator: bool,
    /// The first tab drawn: at the strip's start, where the pane's own edge is.
    first: bool,
    width: f32,
    strip: &'a SharedString,
    anchor: &'a Entity<Option<Bounds<Pixels>>>,
    drop: Option<&'a Moves>,
}

fn tooltip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |window, cx| crate::tooltip::view(text.clone(), window, cx)
}

fn changed_dot(i: usize, p: &Palette) -> impl IntoElement + use<> {
    div()
        .id(("tab-changed", i))
        .role(Role::Image)
        .aria_label("Changed this session")
        .test_support()
        .flex_none()
        .size(px(DOT))
        
        .bg(p.caution.hsla())
        .tooltip(tooltip("Changed this session".into()))
}

fn problems_glyph(i: usize, problems: usize, p: &Palette) -> impl IntoElement + use<> {
    let _ = problems;
    let what = SharedString::from("This asset has validation problems");
    div()
        .id(("tab-problems", i))
        .role(Role::Image)
        .aria_label(what.clone())
        .test_support()
        .flex_none()
        .text_color(p.danger.hsla())
        .tooltip(tooltip(what))
        .child(Icon::Warning.xsmall())
}

/// The tab as something to pick up and drop on, when its strip takes drops.
fn with_drag<E: StatefulInteractiveElement + InteractiveElement>(el: E, moves: Option<&Moves>, tab: &Tab, strip: &SharedString, i: usize, p: &Palette) -> E {
    let accent = p.accent.hsla();
    match moves {
        None => el,
        Some(Moves::Strip(drop)) => {
            let drop = drop.clone();
            let payload = TabDrag { strip: strip.clone(), index: i, title: tab.title.clone() };
            el.on_drag(payload, move |d, _, _, cx| cx.new(|_| TabGhost(d.title.clone())))
                .drag_over::<TabDrag>(move |s, _, _, _| s.border_l_2().border_color(accent))
                .on_drop::<TabDrag>(move |d, window, cx| drop(d.clone(), i, window, cx))
        }
        Some(Moves::Dock(dock)) => {
            let el = match dock.drags.get(i).cloned().flatten() {
                Some(drag) => {
                    let title = tab.title.clone();
                    el.on_drag(drag, move |d, offset, _, cx| {
                        cx.stop_propagation();
                        d.set_drag_offset(offset);
                        cx.new(|_| TabGhost(title.clone()))
                    })
                }
                None => el,
            };
            if !dock.group.is_droppable() {
                return el;
            }
            let dock = dock.clone();
            el.drag_over::<DragPanel>(move |s, _, _, _| s.border_l_2().border_color(accent))
                .on_drop::<DragPanel>(move |d, window, cx| {
                    // The strip around the tab takes drops too (append); this one is the tab's.
                    cx.stop_propagation();
                    dock.group.drop_panel(d.clone(), Some(i), true, window, cx);
                })
        }
    }
}

/// The fills a tab draws with, worked out once per strip.
struct Look {
    /// Under the pointer: a faint neutral, never a block of colour.
    hover: gpui_kit::Hsla,
    /// The hairlines: the selected tab's sides, the short separators, the strip's foot. The panes' own rim.
    rim: gpui_kit::Hsla,
    /// The catchlight under the selected tab's top bar, as on the card it heads. Empty in a light theme and under a
    /// contrast theme.
    sheen: Vec<gpui_kit::BoxShadow>,
    forced: bool,
}

impl Look {
    fn new(cx: &App) -> Self {
        // The pane's sheen starts under a 1 px border; the tab's top bar is 2 px, so the line sits one pixel lower.
        // Only the inner line: a drop shadow would fall on the editor the tab is part of.
        let sheen = crate::elevation::pane_sheen(cx)
            .into_iter()
            .filter(|s| s.inset)
            .map(|s| gpui_kit::BoxShadow { offset: point(s.offset.x, s.offset.y + px(1.)), ..s })
            .collect();
        Look { hover: crate::primitives::whisper(cx), rim: crate::elevation::pane_rim(cx), sheen, forced: crate::theme::forced_colors(cx) }
    }
}

fn draw_tab(d: DrawTab<'_>, look: &Look, p: &Palette, emit: impl Fn(TabEvent, &mut Window, &mut App) + Clone + 'static) -> AnyElement {
    let DrawTab { index: i, tab, shown, selected, focused, separator, first, width, strip, anchor, drop } = d;
    let group = SharedString::from(format!("{strip}-tab-{i}"));
    let (hover, close_hover) = (look.hover, p.hover);
    let (fg, muted) = (p.fg.hsla(), p.muted.hsla());

    let close = {
        let emit = emit.clone();
        div()
            .id(("tab-close", i))
            .role(Role::Button)
            .aria_label(format!("Close {}", tab.title))
            .test_support()
            .flex_none()
            .size(px(CLOSE))
            .rounded(Radius::Xs.px())
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(muted)
            // Its slot is always kept; it shows on the selected tab and under the pointer.
            .opacity(if focused || selected { 1.0 } else { 0.0 })
            .group_hover(group.clone(), |s| s.opacity(1.0))
            .hover(move |s| s.bg(close_hover.hsla()).text_color(fg))
            .tooltip(tooltip("Close".into()))
            .child(Icon::Close.xsmall())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                emit(TabEvent::Close(i), window, cx);
            })
    };

    let title = {
        let mut t = div().flex_1().min_w_0().truncate().child(SharedString::from(shown.to_string()));
        if tab.preview || tab.stock {
            t = t.italic();
        }
        t
    };

    // What leads the title says what the document is: in its kind's colour, or in the text's own when it has none.
    let lead_oklch = tab.kind.map_or(if selected { p.fg } else { p.muted }, |k| p.kind(k));
    let lead_color = lead_oklch.hsla();
    let lead = match (tab.icon, &tab.code, &tab.glyph, tab.kind) {
        (Some(icon), _, _, _) => Some(div().flex_none().w(px(GLYPH)).flex().justify_center().text_color(lead_color).child(icon.small()).into_any_element()),
        (None, Some(code), _, _) => Some(crate::icon::code_badge(code.clone(), lead_oklch, look.forced)),
        (None, None, Some(g), _) => Some(
            div()
                .flex_none()
                .w(px(TYPE_GLYPH))
                .text_size(px(Text::Body.size_px()))
                .text_center()
                .text_color(lead_color)
                .child(g.clone())
                .into_any_element(),
        ),
        (None, None, None, Some(k)) => Some(div().flex_none().size(px(DOT)).bg(p.kind(k).hsla()).into_any_element()),
        (None, None, None, None) => None,
    };

    let line = look.rim;
    let mut el = div()
        .id(("tab", i))
        .group(group)
        .role(Role::Tab)
        .aria_label(tab.title.clone())
        .aria_selected(selected)
        .test_support()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(GAP))
        .w(px(width))
        .h_full()
        .pl(px(PAD_LEFT))
        .pr(px(PAD_RIGHT))
        .relative()
        // The top bar is the selection's 2 px, there on every tab so selecting one moves nothing.
        .border_t_2()
        .border_color(gpui_kit::transparent_black())
        .text_size(px(Text::Body.size_px()))
        .cursor_pointer()
        .tooltip(tooltip(tab.title.clone()))
        .children(lead)
        .child(title)
        // Reserve the modified mark on document tabs so an edit does not move Close.
        .children((tab.changed || tab.closable).then(|| div().flex_none().size(px(DOT)).children(tab.changed.then(|| changed_dot(i, p)))))
        .children((tab.problems > 0).then(|| problems_glyph(i, tab.problems, p)))
        .children(tab.closable.then_some(close));

    el = if selected {
        let anchor = anchor.clone();
        // The card's own colour, full height over the strip's hairline, with an edge each side: the tab is the top of
        // the editor under it. At the strip's start the pane's own edge is the left one. Its top corners are chamfered
        // and it wears the card's catchlight under its accent bar; the side edges start below the corners.
        el.bg(p.card.hsla())
            .text_color(fg)
            .border_color(p.accent.hsla())
            .rounded_tl(Radius::Sm.px())
            .rounded_tr(Radius::Sm.px())
            .shadow(look.sheen.clone())
            .children((!first).then(|| div().absolute().left_0().top(Radius::Sm.px()).bottom_0().w(px(1.)).bg(line)))
            .child(div().absolute().right_0().top(Radius::Sm.px()).bottom_0().w(px(1.)).bg(line))
            .on_prepaint(move |bounds, _, cx| anchor.update(cx, |a, _| *a = Some(bounds)))
    } else {
        // A short hairline between neighbours, clear of the strip's foot: the tabs read as a calm run, not boxes.
        el.text_color(muted)
            .hover(move |s| s.bg(hover).text_color(fg))
            .children(separator.then(|| div().absolute().right_0().top(px(9.)).bottom(px(9.)).w(px(1.)).bg(line)))
    };
    let el = el.on_click({
        let emit = emit.clone();
        move |event: &gpui_kit::ClickEvent, window, cx| {
            emit(if event.click_count() >= 2 { TabEvent::Keep(i) } else { TabEvent::Select(i) }, window, cx)
        }
    });
    let el = with_drag(el, drop, tab, strip, i, p);
    let el = el
        .on_mouse_up(MouseButton::Middle, {
            let (emit, closable) = (emit.clone(), tab.closable);
            move |_, window, cx| {
                cx.stop_propagation();
                if closable {
                    emit(TabEvent::Close(i), window, cx);
                }
            }
        })
        .on_mouse_down(MouseButton::Right, move |_, window, cx| emit(TabEvent::Menu(i), window, cx));
    if tab.menu.is_empty() {
        el.into_any_element()
    } else {
        el.context_menu(Rc::new(tab.menu.clone())).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_titles_are_untouched() {
        assert_eq!(middle_trim("zm_castle_banner"), "zm_castle_banner");
        let exactly = "a".repeat(26);
        assert_eq!(middle_trim(&exactly), exactly);
    }

    #[test]
    fn long_titles_keep_13_and_12_around_an_ellipsis() {
        let title = "abcdefghijklmnopqrstuvwxyz0123456789";
        let trimmed = middle_trim(title);
        assert_eq!(trimmed, "abcdefghijklm\u{2026}yz0123456789");
        assert_eq!(trimmed.chars().count(), 26);
    }

    #[test]
    fn trimming_counts_characters_not_bytes() {
        let title = "\u{e9}".repeat(40);
        let trimmed = middle_trim(&title);
        assert_eq!(trimmed.chars().count(), 26);
    }

    #[test]
    fn everything_fits_with_no_button() {
        let run = plan(&[100.0, 100.0, 100.0], 1, 0, 400.0, 60.0);
        assert_eq!(run, Run { start: 0, end: 3, hidden_left: 0, hidden_right: 0 });
    }

    #[test]
    fn run_always_contains_the_selected_tab() {
        let widths = [100.0; 10];
        for selected in 0..10 {
            for start in 0..10 {
                let run = plan(&widths, selected, start, 450.0, 60.0);
                assert!(run.start <= selected && selected < run.end, "selected {selected} from start {start}: {run:?}");
                assert!(run.end - run.start <= 3, "390 px of room holds three: {run:?}");
            }
        }
    }

    #[test]
    fn run_slides_only_as_far_as_needed() {
        let widths = [100.0; 10];
        // Showing 2..5; selecting 5 moves the run by one.
        assert_eq!(plan(&widths, 5, 2, 450.0, 60.0).start, 3);
        // Selecting a tab already in the run leaves it be.
        assert_eq!(plan(&widths, 3, 2, 450.0, 60.0).start, 2);
        // Selecting one before the run pulls the start back to it.
        assert_eq!(plan(&widths, 1, 2, 450.0, 60.0).start, 1);
    }

    #[test]
    fn reaching_the_end_uses_the_spare_room() {
        let widths = [100.0; 5];
        // Room for three tabs; the run ends on the last one and starts three before it.
        let run = plan(&widths, 4, 4, 450.0, 60.0);
        assert_eq!((run.start, run.end), (2, 5));
        assert_eq!((run.hidden_left, run.hidden_right), (2, 0));
    }

    #[test]
    fn a_tab_wider_than_the_room_is_still_shown() {
        let run = plan(&[500.0, 100.0], 0, 0, 300.0, 60.0);
        assert_eq!((run.start, run.end), (0, 1));
    }

    #[test]
    fn overflow_buttons_read_as_the_spec() {
        assert_eq!(overflow_label(0, 3), "3 more \u{203A}");
        assert_eq!(overflow_label(2, 0), "\u{2039} 2 more");
        assert_eq!(overflow_label(2, 3), "\u{2039} 2 \u{00B7} 3 \u{203A}");
    }
}
