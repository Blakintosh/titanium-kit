//! L3 `CommandPalette`: a search field over a ranked list. ↑↓ move, Enter or a click runs, Esc closes (BB-PAL-01/02).
//! The app supplies ranking and running through `PaletteSource`. The same frame serves pickers (the run-map picker,
//! BB-RUNMAP-02/04): group headings, rows that can't be picked and say why, the current choice, and the source's own
//! placeholder, footer and empty text.
//!
//! The palette draws what the source ranked and marks why each row is there: the characters of the title the query
//! matched read brighter and heavier than the rest. The marking is the kit's own (a substring, else the query's
//! characters in order), worked out once per list, never while drawing.

use std::ops::Range;

use crate::dialog_layer::DialogBuilder;
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, Focusable as _, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, StyledText,
    Subscription, TestSupportExt, Window, div, px, uniform_list,
};

use crate::controls::{Badge, Kbd};
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::{Kind, Palette, Theme};
use crate::tokens::{Radius, Text};

/// One row in the palette.
#[derive(Clone, Debug, Default)]
pub struct PaletteItem {
    pub title: SharedString,
    pub detail: SharedString,
    /// "MAP", "MOD", "Tool".
    pub badge: Option<SharedString>,
    /// The row's key, as a menu writes it: keys joined by `+`, chords by a space ("Ctrl+Shift+P", "Ctrl+K Ctrl+S",
    /// "Ctrl++"). Each key is drawn as its own keycap.
    pub shortcut: Option<SharedString>,
    /// A group heading ("Your maps"): never selected or run.
    pub header: bool,
    /// Listed but can't be run; the reason replaces the detail and is the row's tooltip.
    pub disabled: Option<SharedString>,
    /// The current choice, marked with a check.
    pub current: bool,
    /// The title is a code name, set in the mono face.
    pub mono: bool,
    /// A text glyph in the row's leading 16 px slot (an asset type's mark, a command's sign). When any row of the list
    /// has a glyph or an icon, every row keeps the slot, so the titles line up.
    pub glyph: Option<SharedString>,
    /// The glyph's (or icon's) colour: a type family's hue. `None` draws it in the muted text colour.
    pub glyph_kind: Option<Kind>,
    /// An icon in the leading slot, drawn at 14 px. Wins over `code` and `glyph` when set.
    pub icon: Option<Icon>,
    /// A 2-character micro-code tile in the leading slot for niche asset types without a dedicated icon. Wins over
    /// `glyph` when `icon` is unset.
    pub code: Option<SharedString>,
}

impl PaletteItem {
    pub fn heading(title: impl Into<SharedString>) -> Self {
        PaletteItem { title: title.into(), header: true, ..Default::default() }
    }

    /// Whether ↑↓, Enter and a click can land on it.
    pub fn selectable(&self) -> bool {
        !self.header && self.disabled.is_none()
    }
}

/// A mode of the palette's query: typed first, it narrows the palette to one kind of thing, and the query row says so
/// with a small badge (">" for commands, "@" for properties).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteMode {
    /// What the query starts with: ">", "@".
    pub prefix: SharedString,
    /// The badge's word: "Commands", "Properties".
    pub label: SharedString,
}

impl PaletteMode {
    pub fn new(prefix: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        PaletteMode { prefix: prefix.into(), label: label.into() }
    }

    /// The modes a source has unless it names its own: `>` commands and `@` properties.
    pub fn defaults() -> Vec<PaletteMode> {
        DEFAULT_MODES.iter().map(|&(prefix, label)| PaletteMode::new(prefix, label)).collect()
    }
}

/// The default modes, as data: prefix, then the badge's word.
const DEFAULT_MODES: [(&str, &str); 2] = [(">", "Commands"), ("@", "Properties")];

/// What the palette searches and runs.
pub trait PaletteSource: 'static {
    /// Items for `query` (empty = the browse list), best first.
    fn items(&mut self, query: &str, cx: &mut App) -> Vec<PaletteItem>;
    /// Runs the item at `index` of the last `items` result.
    fn run(&mut self, index: usize, window: &mut Window, cx: &mut App);
    /// The search field's placeholder.
    fn placeholder(&self) -> SharedString {
        "Run a command or switch project".into()
    }
    /// The dialog's accessible name.
    fn label(&self) -> SharedString {
        "Command palette".into()
    }
    /// The line under the list. Empty shows the keys instead (↑↓ Navigate, ↵ Open, Esc Close). With no items, this
    /// text is the list's empty state.
    fn footer(&self, query: &str, items: &[PaletteItem]) -> SharedString {
        let _ = query;
        if items.is_empty() { "No commands or projects match".into() } else { SharedString::default() }
    }
    /// The query's modes: a query that starts with a mode's prefix shows the mode's badge in the query row. Asked once,
    /// when the palette opens. A picker with no modes returns an empty list.
    fn modes(&self) -> Vec<PaletteMode> {
        PaletteMode::defaults()
    }
    /// Items a slow search finished since `items` answered `query` (a scan on another thread). The palette asks
    /// whenever the source notifies; `None` leaves the list as it is.
    fn ready(&mut self, query: &str, cx: &mut App) -> Option<Vec<PaletteItem>> {
        let _ = (query, cx);
        None
    }
    /// Ctrl+Enter: the app takes the whole query rather than one row (the Explorer keeps it as its filter). True when
    /// it did, and the palette closes.
    fn accept_query(&mut self, query: &str, window: &mut Window, cx: &mut App) -> bool {
        let _ = (query, window, cx);
        false
    }
    /// The palette closed, by Esc or after a pick: the app gives the keyboard back to where it was.
    fn closed(&mut self, window: &mut Window, cx: &mut App) {
        let _ = (window, cx);
    }
    /// The search field, handed over when the palette opens, so a side panel can write the query it shows.
    fn attach(&mut self, input: Entity<TextInput>, cx: &mut App) {
        let _ = (input, cx);
    }
    /// A panel drawn beside the list (the Explorer's search fields); `None` draws the palette alone. Asked each time
    /// the palette is drawn, and drawn again whenever the source notifies.
    fn side(&mut self, query: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let _ = (query, window, cx);
        None
    }
    /// Enter, before it runs the highlighted row: true when the source took it (a side panel's field finishing a word).
    fn intercept_enter(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let _ = (window, cx);
        false
    }
    /// The row highlighted after the list is rebuilt.
    fn initial(&self, query: &str, items: &[PaletteItem]) -> Option<usize> {
        let _ = query;
        items.iter().position(PaletteItem::selectable)
    }
}

/// What a row draws beyond its item, worked out when the list or the query changes so drawing only reads it.
#[derive(Clone, Debug, Default)]
struct RowView {
    /// Byte ranges of the title the query matched.
    matches: Vec<Range<usize>>,
    /// The shortcut's keycaps, chord by chord.
    keys: Vec<Vec<SharedString>>,
}

/// One list as the palette draws it: the rows' views, whether the leading slot is kept, and the mode typed.
#[derive(Clone, Debug, Default)]
struct ListView {
    rows: Vec<RowView>,
    lead: bool,
    mode: Option<PaletteMode>,
}

impl ListView {
    fn new(items: &[PaletteItem], query: &str, modes: &[PaletteMode]) -> Self {
        let mode = active_mode(modes, query);
        let visible = mode.map_or(query, |m| &query[m.prefix.len()..]);
        let rows = items
            .iter()
            .map(|item| RowView {
                matches: if item.header { Vec::new() } else { match_ranges(&item.title, visible) },
                keys: item.shortcut.as_deref().map(keycaps).unwrap_or_default(),
            })
            .collect();
        let lead = items.iter().any(|i| !i.header && (i.icon.is_some() || i.code.is_some() || i.glyph.is_some()));
        ListView { rows, lead, mode: mode.cloned() }
    }
}

/// The mode whose prefix `query` starts with; the longest wins when one prefix starts another.
fn active_mode<'a>(modes: &'a [PaletteMode], query: &str) -> Option<&'a PaletteMode> {
    modes.iter().filter(|m| !m.prefix.is_empty() && query.starts_with(m.prefix.as_ref())).max_by_key(|m| m.prefix.len())
}

/// Whether two characters are the same letter, ignoring case (by Unicode's lower-case mapping, so `É` meets `é`).
fn same(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// Where `needle` (not empty) first occurs in `hay`, ignoring case: byte range of `hay`.
fn substring(hay: &str, needle: &str) -> Option<Range<usize>> {
    'start: for (start, _) in hay.char_indices() {
        let mut rest = hay[start..].char_indices();
        let mut end = start;
        for n in needle.chars() {
            match rest.next() {
                Some((i, h)) if same(h, n) => end = start + i + h.len_utf8(),
                _ => continue 'start,
            }
        }
        return Some(start..end);
    }
    None
}

/// `needle`'s characters in order through `hay`, each at its first chance, as runs of `hay`; `None` when one is missing.
fn subsequence(hay: &str, needle: &str) -> Option<Vec<Range<usize>>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut chars = hay.char_indices();
    for n in needle.chars() {
        let (i, h) = chars.by_ref().find(|&(_, h)| same(h, n))?;
        let run = i..i + h.len_utf8();
        match runs.last_mut() {
            Some(last) if last.end == run.start => last.end = run.end,
            _ => runs.push(run),
        }
    }
    Some(runs)
}

/// The byte ranges of `title` that `query` matched, in order and not overlapping. The whole query as a substring first
/// (ignoring case); else each word of it, as a substring or else as its characters in order. A word that matches
/// nothing (a filter such as `type:weapon`) marks nothing, and the rest still mark. An empty query marks nothing.
pub(crate) fn match_ranges(title: &str, query: &str) -> Vec<Range<usize>> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    if let Some(range) = substring(title, query) {
        return vec![range];
    }
    let mut runs: Vec<Range<usize>> = Vec::new();
    for word in query.split_whitespace() {
        match substring(title, word) {
            Some(range) => runs.push(range),
            None => runs.extend(subsequence(title, word).unwrap_or_default()),
        }
    }
    runs.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(runs.len());
    for run in runs {
        match merged.last_mut() {
            Some(last) if run.start <= last.end => last.end = last.end.max(run.end),
            _ => merged.push(run),
        }
    }
    merged
}

/// A shortcut as keycaps: chords split on spaces, keys on `+`. A `+` with no key before it is the plus key itself
/// (`Ctrl++` is Ctrl and +), as is a trailing one (`Ctrl+`). Key names have no spaces in them.
pub(crate) fn keycaps(shortcut: &str) -> Vec<Vec<SharedString>> {
    shortcut.split_whitespace().map(chord_keys).filter(|chord| !chord.is_empty()).collect()
}

fn chord_keys(chord: &str) -> Vec<SharedString> {
    let mut keys = Vec::new();
    let mut key = String::new();
    let mut after_plus = false;
    for c in chord.chars() {
        if c == '+' && !key.is_empty() {
            keys.push(SharedString::from(std::mem::take(&mut key)));
            after_plus = true;
        } else {
            key.push(c);
            after_plus = false;
        }
    }
    if !key.is_empty() {
        keys.push(key.into());
    } else if after_plus {
        keys.push("+".into());
    }
    keys
}

struct PaletteState {
    input: Entity<TextInput>,
    query: String,
    items: Vec<PaletteItem>,
    view: ListView,
    modes: Vec<PaletteMode>,
    selected: Option<usize>,
    /// Keeps the selected row on screen as the keys move it.
    scroll: gpui_kit::UniformListScrollHandle,
    _sub: Subscription,
    _ready: Subscription,
    _typed: Subscription,
}

impl PaletteState {
    /// A new list (or a new query for it): what each row marks is worked out here, once.
    fn set(&mut self, query: String, items: Vec<PaletteItem>) {
        self.view = ListView::new(&items, &query, &self.modes);
        self.items = items;
        self.query = query;
    }

    /// The next selectable row from the current one, `down` or up; stays put at either end.
    fn step(&mut self, down: bool) {
        let len = self.items.len();
        let mut i = self.selected.unwrap_or(if down { usize::MAX } else { len });
        loop {
            let next = if down { i.wrapping_add(1) } else { i.wrapping_sub(1) };
            if next >= len {
                return;
            }
            i = next;
            if self.items[i].selectable() {
                self.selected = Some(i);
                self.scroll.scroll_to_item(i, gpui_kit::ScrollStrategy::Top);
                return;
            }
        }
    }

    /// Page Up / Page Down: a page of rows (the seven the list shows) at a time, stopping at either end.
    fn page(&mut self, down: bool) {
        for _ in 0..PAGE {
            self.step(down);
        }
    }
}

/// Rows the list shows at once, and how far Page Up / Page Down move.
const PAGE: usize = 7;
/// A row's height: one line of body text with room to breathe, the same for headings (the list is uniform).
const ROW: f32 = 34.;
/// The query row's height.
const QUERY_ROW: f32 = 44.;
/// The leading slot (icon or glyph), and where it starts inside a row and inside the query row, so the magnifier and
/// the rows' icons share one column.
const LEAD: f32 = 16.;
const INSET: f32 = 10.;
/// The palette's width alone, and with a side panel.
const WIDTH: f32 = 600.;
const WIDTH_SIDE: f32 = 880.;

/// Opens the palette over the window.
pub fn open<S: PaletteSource>(source: Entity<S>, window: &mut Window, cx: &mut App) {
    open_with(source, "", window, cx);
}

/// Opens the palette with `initial` already typed (a mode prefix such as ">"), the caret after it, and the list for it.
pub fn open_with<S: PaletteSource>(source: Entity<S>, initial: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    let initial: SharedString = initial.into();
    let placeholder = source.read(cx).placeholder();
    let label = source.read(cx).label();
    let input = cx.new(|cx| crate::field::text_input(placeholder, window, cx));
    let state = new_state(&source, &input, &initial, cx);
    source.update(cx, |s, cx| s.attach(input.clone(), cx));
    // The dialog takes focus as it opens; hand it to the search field once it has.
    let focus_input = input.clone();
    let typed = initial.clone();
    window.defer(cx, move |window, cx| {
        focus_input.update(cx, |i, cx| {
            if !typed.is_empty() {
                i.set_value(typed, window, cx);
            }
            i.focus(window, cx);
        })
    });
    crate::tokens::motion::sync(cx);
    open_dialog(source, state, label, window, cx);
}

/// The palette's state: the list for `initial`, kept in step with the field and with a slow search finishing.
fn new_state<S: PaletteSource>(source: &Entity<S>, input: &Entity<TextInput>, initial: &str, cx: &mut App) -> Entity<PaletteState> {
    let modes = source.read(cx).modes();
    let (source, input) = (source.clone(), input.clone());
    cx.new(|cx: &mut gpui_kit::Context<PaletteState>| {
        let source_for_sub = source.clone();
        let sub = cx.subscribe(&input, move |state: &mut PaletteState, input, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Change) {
                let query = input.read(cx).value().to_string();
                let items = source_for_sub.update(cx, |s, cx| s.items(&query, cx));
                state.selected = source_for_sub.read(cx).initial(&query, &items);
                state.set(query, items);
                cx.notify();
            }
        });
        // A value a side panel wrote into the field (no typing event) is searched for all the same.
        let source_for_value = source.clone();
        let typed = cx.observe(&input, move |state: &mut PaletteState, input, cx| {
            let query = input.read(cx).value().to_string();
            if query != state.query {
                let items = source_for_value.update(cx, |s, cx| s.items(&query, cx));
                state.selected = source_for_value.read(cx).initial(&query, &items);
                state.set(query, items);
                cx.notify();
            }
        });
        let ready = cx.observe(&source, |state: &mut PaletteState, source, cx| {
            let query = state.query.clone();
            if let Some(items) = source.update(cx, |s, cx| s.ready(&query, cx)) {
                state.selected = source.read(cx).initial(&query, &items);
                state.set(query, items);
            }
            // A side panel may have changed under it.
            cx.notify();
        });
        let items = source.update(cx, |s, cx| s.items(initial, cx));
        let selected = source.read(cx).initial(initial, &items);
        PaletteState {
            input: input.clone(),
            query: initial.to_string(),
            view: ListView::new(&items, initial, &modes),
            items,
            modes,
            selected,
            scroll: gpui_kit::UniformListScrollHandle::new(),
            _sub: sub,
            _ready: ready,
            _typed: typed,
        }
    })
}

/// The palette's dialog, drawn afresh from `state` on every frame.
fn open_dialog<S: PaletteSource>(
    source: Entity<S>,
    state: Entity<PaletteState>,
    label: SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    crate::dialog_layer::open(window, cx, move |dialog: DialogBuilder, window, cx| {
        let p = Theme::get(cx).palette;
        let forced = crate::theme::forced_colors(cx);
        let typed = state.read(cx).query.clone();
        let side = source.update(cx, |s, cx| s.side(&typed, window, cx));
        let st = state.read(cx);
        let count = st.items.len();
        let footer = source.read(cx).footer(&st.query, &st.items);
        let state_keys = state.clone();
        let accept_source = source.clone();
        let enter_source = source.clone();
        let list = if count == 0 {
            // The source's footer is its empty state; the footer line then shows the keys.
            empty_state(footer.clone(), if side.is_some() { PAGE as f32 * ROW } else { ROW * 2. }, &p)
        } else {
            list(&source, &state, st.scroll.clone(), if side.is_some() { PAGE } else { count.min(PAGE) }, count)
        };
        let footer = if count == 0 { SharedString::default() } else { footer };
        let width = if side.is_some() { WIDTH_SIDE } else { WIDTH };
        let content = div()
            .id("palette")
            .role(Role::Dialog)
            .aria_label(label.clone())
            .test_support()
            .flex()
            .flex_col()
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                if k.key == "enter" && !k.modifiers.control && enter_source.update(cx, |s, cx| s.intercept_enter(window, cx)) {
                    cx.stop_propagation();
                    return;
                }
                if k.key == "enter" && k.modifiers.control {
                    let query = state_keys.read(cx).query.clone();
                    if accept_source.update(cx, |s, cx| s.accept_query(&query, window, cx)) {
                        cx.stop_propagation();
                        crate::dialog_layer::close(window, cx);
                    }
                    return;
                }
                list_keys(&state_keys, event, cx)
            })
            .child(query_row(&st.input, st.view.mode.as_ref(), &p, forced))
            .child(match side {
                Some(side) => div()
                    .mt(px(6.))
                    .flex()
                    .child(
                        div()
                            .w(px(330.))
                            .flex_none()
                            .pr(px(12.))
                            .mr(px(8.))
                            .border_r_1()
                            .border_color(p.border.hsla())
                            .child(side),
                    )
                    .child(div().flex_1().min_w_0().child(list))
                    .into_any_element(),
                None => div().mt(px(6.)).child(list).into_any_element(),
            })
            .child(footer_row(footer, &p));
        // Enter is the dialog's own confirm key, so the selected item runs from on_ok.
        let ok_state = state.clone();
        let ok_source = source.clone();
        let close_source = source.clone();
        dialog
            .w(px(width))
            .on_close(move |_, window, cx| {
                let source = close_source.clone();
                window.defer(cx, move |window, cx| source.update(cx, |s, cx| s.closed(window, cx)));
            })
            .on_ok(move |_, window, cx| {
                // A side panel's field takes Enter for itself (the dialog's confirm key reaches here first).
                if ok_source.update(cx, |s, cx| s.intercept_enter(window, cx)) {
                    return false;
                }
                let Some(index) = ok_state.read(cx).selected else { return false };
                if !ok_state.read(cx).items.get(index).is_some_and(PaletteItem::selectable) {
                    return false;
                }
                let source = ok_source.clone();
                window.defer(cx, move |window, cx| source.update(cx, |s, cx| s.run(index, window, cx)));
                true
            })
            .child(content)
    });
}

/// The list, `rows` rows tall: only the rows on screen are drawn, and a click on one closes the palette and runs it.
fn list<S: PaletteSource>(
    source: &Entity<S>,
    state: &Entity<PaletteState>,
    scroll: gpui_kit::UniformListScrollHandle,
    rows: usize,
    count: usize,
) -> AnyElement {
    let (source, state) = (source.clone(), state.clone());
    uniform_list("palette-items", count, move |range, _, cx| {
        let p = Theme::get(cx).palette;
        let forced = crate::theme::forced_colors(cx);
        let st = state.read(cx);
        range
            .map(|i| {
                let source = source.clone();
                let row = Row { index: i, item: &st.items[i], view: &st.view.rows[i], lead: st.view.lead };
                render_item(row, st.selected == Some(i), &p, forced, move |window, cx| {
                    let source = source.clone();
                    crate::dialog_layer::close(window, cx);
                    window.defer(cx, move |window, cx| source.update(cx, |s, cx| s.run(i, window, cx)));
                })
            })
            .collect::<Vec<AnyElement>>()
    })
    .track_scroll(&scroll)
    .h(px(ROW * rows as f32))
    .into_any_element()
}

/// ↑↓ move a row and Page Up/Down a page; Home and End stay the search box's caret keys.
fn list_keys(state: &Entity<PaletteState>, event: &KeyDownEvent, cx: &mut App) {
    let key = event.keystroke.key.as_str();
    let page = key == "pagedown" || key == "pageup";
    if key == "down" || key == "up" || page {
        state.update(cx, |s, cx| {
            let down = key == "down" || key == "pagedown";
            if page { s.page(down) } else { s.step(down) }
            cx.notify();
        });
        cx.stop_propagation();
    }
}

/// The query row: the magnifier in the rows' icon column, the mode's badge, then the text, bare on the palette's own
/// surface (the hairline under it is the edge). A press anywhere on the row puts the caret in the text.
fn query_row(input: &Entity<TextInput>, mode: Option<&PaletteMode>, p: &Palette, forced: bool) -> AnyElement {
    let prefix = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().w(px(LEAD)).flex_none().flex().justify_center().text_color(p.muted.hsla()).child(Icon::Search.small()))
        .children(mode.map(|m| mode_badge(m.label.clone(), p, forced)));
    let field = crate::textbox::TextBox::new(input)
        .appearance(false)
        .with_size(crate::chrome_button::Size::Large)
        .cleanable(true)
        .prefix(prefix)
        .text_size(px(Text::Subhead.size_px()));
    let focus = input.clone();
    div()
        .flex_none()
        .h(px(QUERY_ROW))
        .flex()
        .items_center()
        .border_b_1()
        .border_color(p.border.hsla())
        .cursor_text()
        .child(div().flex_1().min_w_0().child(field))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let handle = focus.read(cx).focus_handle(cx);
            if !handle.is_focused(window) {
                handle.focus(window, cx);
            }
        })
        .into_any_element()
}

/// The mode's word in a quiet accent pill. Under a contrast theme the pill is an edge, not a tint.
fn mode_badge(label: SharedString, p: &Palette, forced: bool) -> AnyElement {
    let pill = div()
        .flex_none()
        .h(px(20.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(Radius::Xs.px())
        .border_1()
        .text_size(px(Text::Caption.size_px()))
        .line_height(px(Text::Caption.line_px()))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.accent.hsla());
    let pill = if forced {
        pill.border_color(p.accent.hsla())
    } else {
        pill.border_color(gpui_kit::transparent_black()).bg(p.accent.with_alpha(0.14).hsla())
    };
    pill.child(label).into_any_element()
}

/// The list's empty state: the source's sentence, quiet and centred.
fn empty_state(text: SharedString, height: f32, p: &Palette) -> AnyElement {
    let text = if text.is_empty() { SharedString::from("No matches") } else { text };
    div()
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .px(px(INSET))
        .text_size(px(Text::Body.size_px()))
        .line_height(px(Text::Body.line_px()))
        .text_color(p.subtle.hsla())
        .child(text)
        .into_any_element()
}

/// Splits a `"key action"` hint segment into keycap labels and the action word when it leads with a known key token.
fn footer_hint(segment: &str) -> Option<(Vec<&'static str>, &str)> {
    let (head, rest) = segment.trim().split_once(' ')?;
    let keys: Vec<&'static str> = match head {
        "↑↓" | "↑/↓" => vec!["↑", "↓"],
        "⏎" | "↵" | "Enter" => vec!["↵"],
        ">" => vec![">"],
        "@" => vec!["@"],
        "Esc" => vec!["Esc"],
        _ => return None,
    };
    Some((keys, rest.trim()))
}

/// The line under the list: the source's sentence (with key-hint segments rendered as keycaps), or with none the keys
/// that work here.
fn footer_row(text: SharedString, p: &Palette) -> AnyElement {
    let row = div()
        .flex_none()
        .mt(px(6.))
        .pt(px(8.))
        .px(px(INSET))
        .min_h(px(26.))
        .flex()
        .items_center()
        .gap(px(12.))
        .border_t_1()
        .border_color(p.border.hsla())
        .text_size(px(Text::Caption.size_px()))
        .line_height(px(Text::Caption.line_px()))
        .text_color(p.subtle.hsla());
    let hint = |keys: &[&str], word: &str| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex().items_center().gap(px(2.)).children(keys.iter().map(|&k| Kbd::new(k.to_owned()))))
            .child(word.to_owned())
    };
    if !text.is_empty() {
        let parts: Vec<&str> = text.split('·').map(str::trim).filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 && parts.iter().any(|s| footer_hint(s).is_some()) {
            return row
                .children(parts.into_iter().map(|part| match footer_hint(part) {
                    Some((keys, word)) => hint(&keys, word).into_any_element(),
                    None => div().child(part.to_owned()).into_any_element(),
                }))
                .into_any_element();
        }
        return row.child(div().flex_1().min_w_0().truncate().child(text)).into_any_element();
    }
    row.child(hint(&["↑", "↓"], "Navigate")).child(hint(&["↵"], "Open")).child(hint(&["Esc"], "Close")).into_any_element()
}

/// A row and what was worked out for it.
struct Row<'a> {
    index: usize,
    item: &'a PaletteItem,
    view: &'a RowView,
    /// Whether the list keeps the leading slot.
    lead: bool,
}

/// A group heading: a quiet small label sitting on the row's bottom edge, so it reads with the rows under it.
fn render_heading(index: usize, title: &SharedString, p: &Palette) -> AnyElement {
    div()
        .id(("palette-item", index))
        .role(Role::Heading)
        .aria_label(title.clone())
        .test_support()
        .w_full()
        .h(px(ROW))
        .px(px(INSET))
        .pb(px(6.))
        .flex()
        .items_end()
        .text_size(px(Text::Micro.size_px()))
        .line_height(px(Text::Micro.line_px()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.subtle.hsla())
        .child(title.clone())
        .into_any_element()
}

/// The leading slot: the icon (it wins), the 2-char code tile, or the glyph, centred in a fixed column, or empty.
fn lead_slot(item: &PaletteItem, color: crate::color::Oklch, forced: bool) -> AnyElement {
    let mark: Option<AnyElement> = match (&item.icon, &item.code, &item.glyph) {
        (Some(icon), _, _) => Some(icon.small().text_color(color.hsla()).into_any_element()),
        (None, Some(code), _) => Some(crate::icon::code_badge(code.clone(), color, forced)),
        (None, None, Some(glyph)) => Some(div().text_color(color.hsla()).child(glyph.clone()).into_any_element()),
        (None, None, None) => None,
    };
    div().w(px(LEAD)).flex_none().flex().items_center().justify_center().children(mark).into_any_element()
}

/// The trailing column: the badge, the current choice's check, then the shortcut's keycaps (chords set further apart
/// than the keys within one).
fn trailing(item: &PaletteItem, view: &RowView, p: &Palette) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .children(item.badge.clone().map(Badge::new))
        .children(item.current.then(|| div().text_color(p.accent.hsla()).child(Icon::Check.small())))
        .children((!view.keys.is_empty()).then(|| {
            div().flex().items_center().gap(px(6.)).children(
                view.keys.iter().map(|chord| div().flex().items_center().gap(px(2.)).children(chord.iter().map(|k| Kbd::new(k.clone())))),
            )
        }))
        .into_any_element()
}

fn render_item(row: Row<'_>, selected: bool, p: &Palette, forced: bool, run: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let Row { index, item, view, lead } = row;
    if item.header {
        return render_heading(index, &item.title, p);
    }
    let disabled = item.disabled.is_some();
    let detail = item.disabled.clone().unwrap_or_else(|| item.detail.clone());
    // The match reads in the text colour and heavier; the rest of a matched title steps back to muted, so the match
    // pops without colouring the row. The selected row keeps its whole title crisp, the weight still marks the match.
    let (title_color, lead_color) = if disabled {
        (p.subtle, p.subtle)
    } else if selected {
        (p.fg, p.fg)
    } else if view.matches.is_empty() {
        (p.fg, p.muted)
    } else {
        (p.muted, p.muted)
    };
    let lead_color = item.glyph_kind.filter(|_| !disabled).map_or(lead_color, |k| p.kind(k));
    let mark = HighlightStyle {
        color: (!disabled).then(|| p.fg.hsla()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let title = StyledText::new(item.title.clone()).with_highlights(view.matches.iter().map(|r| (r.clone(), mark)));
    let mut title = div().min_w_0().truncate().text_color(title_color.hsla()).child(title);
    if item.mono {
        title = title.font_family(Text::Mono.family());
    }
    let slot = lead.then(|| lead_slot(item, lead_color, forced));
    let mut el = div()
        .id(("palette-item", index))
        .role(Role::ListItem)
        .aria_label(item.title.clone())
        .aria_selected(selected)
        .test_support()
        .w_full()
        .h(px(ROW))
        // A border that is always there (clear unless a contrast theme marks the selection with it), so selecting a
        // row moves nothing; its pixel is part of the inset that lines the row up with the query row.
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .px(px(INSET - 1.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(Radius::Sm.px())
        .text_size(px(Text::Body.size_px()))
        .line_height(px(Text::Body.line_px()))
        .children(slot)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(px(8.))
                .child(title)
                .children((!detail.is_empty()).then(|| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(Text::Caption.size_px()))
                        .line_height(px(Text::Caption.line_px()))
                        .text_color(p.subtle.hsla())
                        .child(detail)
                })),
        )
        .child(trailing(item, view, p));
    if let Some(reason) = item.disabled.clone() {
        el = el.tooltip(move |window, cx| crate::tooltip::view(reason.clone(), window, cx));
    } else {
        let hover = if forced { p.hover } else { p.hover.with_alpha(0.55) };
        el = el.cursor_pointer().hover(move |s| s.bg(hover.hsla())).on_click(move |_, window, cx| run(window, cx));
    }
    if selected {
        el = el.bg(p.hover.hsla());
        if forced {
            el = el.border_color(p.accent.hsla());
        }
    }
    el.into_any_element()
}

/// The palette's rows as it draws them, without the dialog (the gallery's story).
pub(crate) fn preview(items: &[PaletteItem], selected: Option<usize>, cx: &App) -> AnyElement {
    preview_rows(items, selected, "", cx)
}

/// [`preview`] with `query` typed: the rows mark what it matched.
fn preview_rows(items: &[PaletteItem], selected: Option<usize>, query: &str, cx: &App) -> AnyElement {
    let p = Theme::get(cx).palette;
    let forced = crate::theme::forced_colors(cx);
    let view = ListView::new(items, query, &PaletteMode::defaults());
    div()
        .w(px(WIDTH))
        .flex()
        .flex_col()
        .children(items.iter().zip(&view.rows).enumerate().map(|(i, (item, row))| {
            render_item(Row { index: i, item, view: row, lead: view.lead }, selected == Some(i), &p, forced, |_, _| {})
        }))
        .into_any_element()
}

// --- Stories -----------------------------------------------------------------------------------------------

/// The palette's own stories: the whole palette at rest, as it opens over a window.
pub fn stories() -> crate::story::Stories {
    use crate::story::Story;
    vec![
        Story { name: "palette/commands", render: story_commands },
        Story { name: "palette/assets", render: story_assets },
        Story { name: "palette/properties", render: story_properties },
        Story { name: "palette/picker", render: story_picker },
        Story { name: "palette/empty", render: story_empty },
        Story { name: "palette/rows", render: story_rows },
    ]
}

/// The palette as the dialog layer shows it, at rest: its shell (drawn here as the layer draws it), the query row with
/// `query` typed, the list and the footer.
fn story_frame(
    key: &'static str,
    query: &'static str,
    items: &[PaletteItem],
    selected: Option<usize>,
    footer: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let input = window.use_keyed_state(key, cx, |window, cx| {
        TextInput::new(window, cx).placeholder("Go to asset, or type > for commands, @ for a property").default_value(query)
    });
    let p = Theme::get(cx).palette;
    let forced = crate::theme::forced_colors(cx);
    let view = ListView::new(items, query, &PaletteMode::defaults());
    let list = if items.is_empty() {
        empty_state(footer.into(), ROW * 2., &p)
    } else {
        div()
            .flex()
            .flex_col()
            .children(items.iter().zip(&view.rows).enumerate().take(PAGE + 2).map(|(i, (item, row))| {
                render_item(Row { index: i, item, view: row, lead: view.lead }, selected == Some(i), &p, forced, |_, _| {})
            }))
            .into_any_element()
    };
    let footer = if items.is_empty() { SharedString::default() } else { SharedString::from(footer) };
    // On the dialog layer's own sheet, so the story shows the padding and corners the open palette has.
    let content = div()
        .flex()
        .flex_col()
        .child(query_row(&input, view.mode.as_ref(), &p, forced))
        .child(div().mt(px(6.)).child(list))
        .child(footer_row(footer, &p));
    div().p(px(24.)).child(crate::dialog_layer::preview(|sheet| sheet.w(px(WIDTH)).child(content), cx)).into_any_element()
}

fn command(title: &str, icon: Option<Icon>, glyph: Option<&str>, keys: Option<&str>, detail: &str) -> PaletteItem {
    PaletteItem {
        title: SharedString::from(title.to_owned()),
        detail: SharedString::from(detail.to_owned()),
        icon,
        glyph: glyph.map(|g| SharedString::from(g.to_owned())),
        shortcut: keys.map(|k| SharedString::from(k.to_owned())),
        ..Default::default()
    }
}

fn asset(title: &str, glyph: &str, kind: Option<Kind>, detail: &str) -> PaletteItem {
    PaletteItem {
        title: SharedString::from(title.to_owned()),
        detail: SharedString::from(detail.to_owned()),
        mono: true,
        glyph: Some(SharedString::from(glyph.to_owned())),
        glyph_kind: kind,
        ..Default::default()
    }
}

/// `>` typed: the Commands badge, icons and glyphs in one column, keycaps (a chord and a plus key), fuzzy marks.
fn story_commands(window: &mut Window, cx: &mut App) -> AnyElement {
    let items = [
        command("Asset: Rename\u{2026}", Some(Icon::Copy), None, Some("F2"), ""),
        command("Asset: Revert to saved", Some(Icon::Undo), None, Some("Ctrl+Shift+R"), "Discards unsaved edits"),
        command("View: Reset zoom", None, Some("\u{25E7}"), Some("Ctrl+0"), ""),
        command("View: Zoom in", Some(Icon::Plus), None, Some("Ctrl++"), ""),
        command("Recent: Reopen closed tab", Some(Icon::Redo), None, Some("Ctrl+K Ctrl+T"), ""),
        command("Settings: Reload extensions", Some(Icon::Build), None, None, "3 installed"),
    ];
    story_frame("palette-story-commands", ">re", &items, Some(1), "", window, cx)
}

/// A name typed: mono asset names with their type's glyph and hue, the detail beside the title, the current one checked.
fn story_assets(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut current = asset("p7_zm_der_banner_torn", "\u{25C7}", Some(Kind::A), "xmodel · props");
    current.current = true;
    let items = [
        PaletteItem::heading("Assets"),
        asset("mtl_banner_torn", "\u{25A8}", Some(Kind::B), "material · props"),
        current,
        asset("zm_castle_banner_lightning", "\u{25C8}", None, "fx · fx_rules"),
        asset("ai_zombie_bn_walk_v1", "\u{2301}", Some(Kind::C), "xanim · anims"),
        PaletteItem { badge: Some("MOD".into()), ..asset("banner_test_map", "\u{25A3}", Some(Kind::D), "map · usermaps") },
    ];
    story_frame("palette-story-assets", "banner", &items, Some(1), "\u{2191}\u{2193} navigate · \u{23CE} open · > commands · @ property · Esc dismiss", window, cx)
}

/// `@` typed: the Properties badge.
fn story_properties(window: &mut Window, cx: &mut App) -> AnyElement {
    let property = |title: &str, detail: &str| command(title, None, Some("\u{2261}"), None, detail);
    let items = [
        property("Fire time", "fireTime · Firing"),
        property("Fire type", "fireType · Firing"),
        property("Burst fire delay", "burstFireDelay · Firing"),
        property("Fire animation", "fire · Animations"),
    ];
    story_frame("palette-story-properties", "@fire", &items, Some(0), "", window, cx)
}

/// A picker: groups, a row that can't be picked and says why, the current choice; no leading column.
fn story_picker(window: &mut Window, cx: &mut App) -> AnyElement {
    let map = |title: &str, detail: &str| PaletteItem {
        title: SharedString::from(title.to_owned()),
        detail: SharedString::from(detail.to_owned()),
        mono: true,
        ..Default::default()
    };
    let items = [
        PaletteItem::heading("Your maps"),
        PaletteItem { current: true, badge: Some("MAP".into()), ..map("zm_castle_redux", "usermaps") },
        PaletteItem { badge: Some("MAP".into()), ..map("mp_nuketown_x", "usermaps") },
        PaletteItem::heading("Mods"),
        PaletteItem { badge: Some("MOD".into()), ..map("weapon_pack", "mods") },
        PaletteItem { disabled: Some("Has no zone file yet".into()), ..map("unfinished_mod", "") },
    ];
    story_frame("palette-story-picker", "", &items, Some(1), "", window, cx)
}

/// Nothing matches: the source's sentence, calm, in the list's place, and the keys in the footer.
fn story_empty(window: &mut Window, cx: &mut App) -> AnyElement {
    story_frame("palette-story-empty", "zz_nothing", &[], None, "No assets match \u{201C}zz_nothing\u{201D}", window, cx)
}

/// Rows alone, every state: selected, hovered-free rest, current, disabled, badge, chord, a long title that truncates.
fn story_rows(_: &mut Window, cx: &mut App) -> AnyElement {
    let items = [
        command("Edit: Copy as weapon_tech.cfg", Some(Icon::Copy), None, Some("Ctrl+Alt+C"), "its own and inherited values"),
        PaletteItem { current: true, ..command("Theme: Graphite", Some(Icon::Sun), None, None, "") },
        PaletteItem { badge: Some("Tool".into()), ..command("Tools: Export to Rust", Some(Icon::Upload), None, None, "") },
        PaletteItem {
            disabled: Some("Open an asset first".into()),
            ..command("Asset: Duplicate to\u{2026}", Some(Icon::Copy), None, Some("Ctrl+D"), "")
        },
        command(
            "A very long command title that runs past the width of the palette and has to truncate",
            None,
            None,
            Some("Ctrl+K Ctrl+S"),
            "with a detail",
        ),
    ];
    div().p(px(24.)).child(preview_rows(&items, Some(0), "co", cx)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked<'a>(title: &'a str, query: &str) -> Vec<&'a str> {
        match_ranges(title, query).into_iter().map(|r| &title[r]).collect()
    }

    #[test]
    fn substring_ignores_case() {
        assert_eq!(marked("View: Show Explorer", "explo"), ["Explo"]);
        assert_eq!(marked("ar_standard_t7", "STAND"), ["stand"]);
    }

    #[test]
    fn subsequence_when_no_substring() {
        assert_eq!(marked("View: Show Explorer", "vse"), ["V", "S", "E"]);
        assert_eq!(marked("mtl_banner_torn", "mbt"), ["m", "b", "t"]);
        // Consecutive characters join into one run.
        assert_eq!(marked("Asset: Rename", "asre"), ["As", "Re"]);
    }

    #[test]
    fn subsequence_runs_merge() {
        assert_eq!(match_ranges("abcdef", "abdf"), vec![0..2, 3..4, 5..6]);
    }

    #[test]
    fn no_match_marks_nothing() {
        assert!(match_ranges("Fire time", "xyz").is_empty());
        assert!(match_ranges("Fire time", "emit").is_empty());
    }

    #[test]
    fn empty_query_marks_nothing() {
        assert!(match_ranges("Fire time", "").is_empty());
        assert!(match_ranges("Fire time", "   ").is_empty());
        assert!(match_ranges("", "a").is_empty());
    }

    #[test]
    fn words_mark_apart_and_filters_mark_nothing() {
        assert_eq!(marked("ar_an94_zm", "ar_an94 type:bulletweapon"), ["ar_an94"]);
        assert_eq!(marked("Fire time", "time fire"), ["Fire", "time"]);
    }

    #[test]
    fn unicode_and_case() {
        assert_eq!(marked("Café Noir", "CAFÉ"), ["Café"]);
        assert_eq!(marked("Ünïcode títle", "ÜNÏ"), ["Ünï"]);
        // A run's ends are on character boundaries of the title, whatever lower-casing does to lengths.
        assert_eq!(marked("İstanbul", "stan"), ["stan"]);
        assert_eq!(marked("→ Next", "nx"), ["N", "x"]);
    }

    #[test]
    fn modes_strip_their_prefix() {
        let modes = PaletteMode::defaults();
        assert_eq!(active_mode(&modes, ">re").map(|m| m.label.as_ref()), Some("Commands"));
        assert_eq!(active_mode(&modes, "@fire").map(|m| m.label.as_ref()), Some("Properties"));
        assert_eq!(active_mode(&modes, "fire"), None);
        let items = [PaletteItem { title: "Rename".into(), ..Default::default() }];
        let view = ListView::new(&items, ">ren", &modes);
        assert_eq!(view.rows[0].matches, vec![0..3]);
        assert!(!view.lead);
        let none = ListView::new(&items, ">ren", &[]);
        assert!(none.mode.is_none());
    }

    #[test]
    fn longest_prefix_wins() {
        let modes = [PaletteMode::new(">", "Commands"), PaletteMode::new(">>", "Shell")];
        assert_eq!(active_mode(&modes, ">>ls").map(|m| m.label.as_ref()), Some("Shell"));
    }

    fn caps(shortcut: &str) -> Vec<Vec<String>> {
        keycaps(shortcut).into_iter().map(|c| c.into_iter().map(|k| k.to_string()).collect()).collect()
    }

    #[test]
    fn keycaps_split() {
        assert_eq!(caps("Ctrl+Shift+P"), [["Ctrl", "Shift", "P"]]);
        assert_eq!(caps("F2"), [["F2"]]);
        assert_eq!(caps("Ctrl+K Ctrl+S"), [vec!["Ctrl", "K"], vec!["Ctrl", "S"]]);
        assert_eq!(caps("  "), Vec::<Vec<String>>::new());
    }

    #[test]
    fn keycaps_plus_key() {
        assert_eq!(caps("Ctrl++"), [["Ctrl", "+"]]);
        assert_eq!(caps("+"), [["+"]]);
        assert_eq!(caps("Ctrl+Shift++"), [["Ctrl", "Shift", "+"]]);
        assert_eq!(caps("Ctrl+"), [["Ctrl", "+"]]);
        assert_eq!(caps("Ctrl++ Ctrl+-"), [vec!["Ctrl", "+"], vec!["Ctrl", "-"]]);
    }
}
