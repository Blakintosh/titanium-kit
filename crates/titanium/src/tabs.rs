//! L3 `TabStrip`: the editor tabs along the top of Apex's document area (AP-EDT-02, 05, 36, 38, 40).
//!
//! The app owns the tab list and which one is selected; the strip draws them and reports what the user did as
//! [`TabEvent`]s. It lays tabs out as one contiguous run that always contains the selected tab and slides only as
//! far as needed, with one button for the tabs that don't fit.

use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Entity, Font, KeyDownEvent, FontStyle, FontWeight, InteractiveElement, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, ParentElement, Pixels, PlatformInput, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt, TextRun, Window, div, point, px,
};

use crate::focus::FocusRing as _;
use crate::icon::Icon;
use crate::menu::{MenuButton, MenuEntry, fill_menu};
use crate::theme::{Kind, Palette, Theme};
use crate::tokens::{ControlSize, Text};

/// A tab title is shown whole up to this many characters, then trimmed in the middle (AP-EDT-05).
pub const TITLE_LIMIT: usize = 26;
/// The widest a tab gets, in px.
const MAX_TAB: f32 = 180.0;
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
    preview: bool,
    /// A shipped asset (Apex's stock assets): its title is italic and the tab is never replaced by a preview.
    stock: bool,
    changed: bool,
    problems: usize,
    menu: Vec<MenuEntry>,
}

impl Tab {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Tab { title: title.into(), kind: None, preview: false, stock: false, changed: false, problems: 0, menu: Vec::new() }
    }
    /// The category dot before the title (an asset's kind).
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = Some(kind);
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
}

/// What the user did on the strip. The index is into the tabs the app passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabEvent {
    /// A tab was chosen: a click, an arrow key, Enter or Space, or its row in the overflow menu.
    Select(usize),
    /// ✕ or a middle-click. The app decides what happens next (Apex: the right neighbour, else the left).
    Close(usize),
    /// The context menu opened on this tab (right-click, Menu key or Shift+F10), so the app can aim "Close other
    /// tabs" and the like at it.
    Menu(usize),
}

type TabHandler = Rc<dyn Fn(TabEvent, &mut Window, &mut App)>;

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
    overflow_order: Option<Vec<usize>>,
    on_event: Option<TabHandler>,
}

impl TabStrip {
    /// `label` names the strip for accessibility ("Open assets").
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, tabs: Vec<Tab>, selected: usize) -> Self {
        TabStrip { id: id.into(), label: label.into(), tabs, selected, overflow_order: None, on_event: None }
    }
    /// The order the overflow menu lists hidden tabs in (Apex: most recently used first). Default: tab order.
    pub fn overflow_order(mut self, order: Vec<usize>) -> Self {
        self.overflow_order = Some(order);
        self
    }
    pub fn on_event(mut self, handler: impl Fn(TabEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_event = Some(Rc::new(handler));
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
const CLOSE: f32 = 18.0;

/// A tab's width: its parts plus the title as drawn, never more than 180.
fn tab_width(window: &Window, tab: &Tab, shown: &str) -> f32 {
    let mut w = PAD_LEFT + PAD_RIGHT + 1.0 + GAP + CLOSE;
    if tab.kind.is_some() {
        w += DOT + GAP;
    }
    if tab.changed {
        w += GAP + DOT;
    }
    if tab.problems > 0 {
        w += GAP + GLYPH;
    }
    (w + measure(window, shown, 13.0, FontWeight::NORMAL, tab.preview || tab.stock) + 1.0).min(MAX_TAB)
}

impl RenderOnce for TabStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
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

        let tabs: Vec<AnyElement> = self
            .tabs
            .iter()
            .enumerate()
            .skip(run.start)
            .take(run.end - run.start)
            .map(|(i, tab)| {
                draw_tab(
                    DrawTab { index: i, tab, shown: &shown[i], selected: i == selected, width: widths[i], strip: &self.id, anchor: &anchor },
                    &p,
                    emit.clone(),
                )
            })
            .collect();

        let more = (run.hidden_left + run.hidden_right > 0).then(|| overflow_menu(&self.id, &self.tabs, self.overflow_order.as_deref(), run, &emit));
        let more_on_left = run.hidden_right == 0;
        let more = more.map(|m| div().flex_none().px(px(4.)).child(m));
        let (more_left, more_right) = if more_on_left { (more, None) } else { (None, more) };

        let state_for_width = state.clone();
        let anchor_for_menu = anchor.clone();
        let keys_emit = emit.clone();
        div()
            .id(self.id)
            .role(Role::TabList)
            .aria_label(self.label)
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(px(HEIGHT + 2.))
            .overflow_hidden()
            .bg(p.sunken.hsla())
            .on_prepaint(move |bounds, _, cx| {
                let inner = f32::from(bounds.size.width) - 2.0;
                state_for_width.update(cx, |s, cx| {
                    if (s.width - inner).abs() > 0.5 {
                        s.width = inner;
                        cx.notify();
                    }
                });
            })
            .on_key_down(move |event, window, cx| handle_keys(event, selected, count, &anchor_for_menu, &keys_emit, window, cx))
            .children(more_left)
            .child(div().flex().flex_none().h_full().children(tabs))
            .children(more_right)
    }
}

/// The menu behind the overflow button: every tab outside the run, marked ‹ when it is hidden to the left and ›
/// when to the right.
fn overflow_menu(
    strip: &SharedString,
    tabs: &[Tab],
    order: Option<&[usize]>,
    run: Run,
    emit: &(impl Fn(TabEvent, &mut Window, &mut App) + Clone + 'static),
) -> MenuButton {
    let order: Vec<usize> = order.map_or_else(|| (0..tabs.len()).collect(), <[usize]>::to_vec);
    let entries: Vec<MenuEntry> = order
        .into_iter()
        .filter(|i| *i < tabs.len() && (*i < run.start || *i >= run.end))
        .map(|i| {
            let mark = if i < run.start { '\u{2039}' } else { '\u{203A}' };
            let emit = emit.clone();
            MenuEntry::item(format!("{mark}  {}", tabs[i].title), move |window, cx| emit(TabEvent::Select(i), window, cx))
        })
        .collect();
    MenuButton::new(SharedString::from(format!("{strip}-more")), overflow_label(run.hidden_left, run.hidden_right), entries)
        .plain()
        .size(ControlSize::Compact)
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
    let menu_key = (k.key == "f10" && k.modifiers.shift && !k.modifiers.control && !k.modifiers.alt) || (k.key == "menu" && !k.modifiers.modified());
    if menu_key {
        let Some(tab) = *anchor.read(cx) else { return };
        cx.stop_propagation();
        emit(TabEvent::Menu(selected), window, cx);
        let at = point(tab.left() + px(40.), tab.center().y);
        window.defer(cx, move |window, cx| {
            let (button, modifiers) = (MouseButton::Right, Modifiers::default());
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers, click_count: 1, first_mouse: false }),
                cx,
            );
            window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers, click_count: 1 }), cx);
        });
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
    width: f32,
    strip: &'a SharedString,
    anchor: &'a Entity<Option<Bounds<Pixels>>>,
}

fn tooltip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

fn changed_dot(i: usize, p: &Palette) -> impl IntoElement + use<> {
    div()
        .id(("tab-changed", i))
        .role(Role::Image)
        .aria_label("Changed this session")
        .test_support()
        .flex_none()
        .size(px(DOT))
        .rounded_full()
        .bg(p.caution.hsla())
        .tooltip(tooltip("Changed this session".into()))
}

fn problems_glyph(i: usize, problems: usize, p: &Palette) -> impl IntoElement + use<> {
    let what = SharedString::from(if problems == 1 { "1 problem".to_string() } else { format!("{problems} problems") });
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

fn draw_tab(d: DrawTab<'_>, p: &Palette, emit: impl Fn(TabEvent, &mut Window, &mut App) + Clone + 'static) -> AnyElement {
    let DrawTab { index: i, tab, shown, selected, width, strip, anchor } = d;
    let group = SharedString::from(format!("{strip}-tab-{i}"));
    let hover = p.hover;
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
            .rounded(px(3.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(muted)
            .opacity(if selected { 1.0 } else { 0.0 })
            .group_hover(group.clone(), |s| s.opacity(1.0))
            .hover(move |s| s.bg(hover.hsla()).text_color(fg))
            .tooltip(tooltip("Close".into()))
            .child(Icon::Close.xsmall())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                emit(TabEvent::Close(i), window, cx);
            })
    };

    let title = {
        let mut t = div().min_w_0().truncate().child(SharedString::from(shown.to_string()));
        if tab.preview || tab.stock {
            t = t.italic();
        }
        t
    };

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
        .text_size(px(13.))
        .cursor_pointer()
        .tooltip(tooltip(tab.title.clone()))
        .children(tab.kind.map(|k| div().flex_none().size(px(DOT)).rounded_full().bg(p.kind(k).hsla())))
        .child(title)
        .children(tab.changed.then(|| changed_dot(i, p)))
        .children((tab.problems > 0).then(|| problems_glyph(i, tab.problems, p)))
        .child(close)
        // A hairline between neighbours, inset from the top and bottom.
        .child(div().absolute().right_0().top(px(7.)).bottom(px(7.)).w(px(1.)).bg(p.border.hsla()));

    el = if selected {
        let anchor = anchor.clone();
        el.bg(p.card.hsla())
            .text_color(fg)
            .border_color(p.accent.hsla())
            .on_prepaint(move |bounds, _, cx| anchor.update(cx, |a, _| *a = Some(bounds)))
    } else {
        el.text_color(muted).hover(move |s| s.bg(hover.hsla()))
    };
    let el = el.on_click({
        let emit = emit.clone();
        move |_, window, cx| emit(TabEvent::Select(i), window, cx)
    });
    let el = el
        .on_mouse_up(MouseButton::Middle, {
            let emit = emit.clone();
            move |_, window, cx| {
                cx.stop_propagation();
                emit(TabEvent::Close(i), window, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, move |_, window, cx| emit(TabEvent::Menu(i), window, cx));
    if tab.menu.is_empty() {
        el.into_any_element()
    } else {
        let menu = Rc::new(tab.menu.clone());
        el.context_menu(move |m: PopupMenu, window, cx| fill_menu(m, &menu, window, cx)).into_any_element()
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
