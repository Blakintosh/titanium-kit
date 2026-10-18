//! L3 `CommandPalette`: a search field over a ranked list. ↑↓ move, Enter or a click runs, Esc closes (BB-PAL-01/02).
//! The app supplies ranking and running through `PaletteSource`. The same frame serves pickers (the run-map picker,
//! BB-RUNMAP-02/04): group headings, rows that can't be picked and say why, the current choice, and the source's own
//! placeholder, footer and empty text.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::{Dialog as KitDialog, DialogEntrance};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt, Window, div, px, uniform_list,
};

use crate::controls::{Badge, Kbd};
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::{Kind, Theme};

/// One row in the palette.
#[derive(Clone, Debug, Default)]
pub struct PaletteItem {
    pub title: SharedString,
    pub detail: SharedString,
    /// "MAP", "MOD", "Tool".
    pub badge: Option<SharedString>,
    pub shortcut: Option<SharedString>,
    /// A group heading ("Your maps"): never selected or run.
    pub header: bool,
    /// Listed but can't be run; the reason replaces the detail.
    pub disabled: Option<SharedString>,
    /// The current choice, marked with a check.
    pub current: bool,
    /// The title is a code name, set in the mono face.
    pub mono: bool,
    /// A glyph in its own 22 px column before the title (an asset type's mark, a command's sign). A row without one
    /// draws no column.
    pub glyph: Option<SharedString>,
    /// The glyph's colour: a type family's hue. `None` draws it in the subtle text colour.
    pub glyph_kind: Option<Kind>,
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
    /// The line under the list.
    fn footer(&self, query: &str, items: &[PaletteItem]) -> SharedString {
        let _ = query;
        if items.is_empty() { "No commands or projects match".into() } else { "Enter or click to run · ↑/↓ to move · Esc to close".into() }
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

struct PaletteState {
    input: Entity<TextInput>,
    query: String,
    items: Vec<PaletteItem>,
    selected: Option<usize>,
    /// Keeps the selected row on screen as the keys move it.
    scroll: gpui_kit::UniformListScrollHandle,
    _sub: Subscription,
    _ready: Subscription,
    _typed: Subscription,
}

impl PaletteState {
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
    let state = cx.new(|cx: &mut gpui_kit::Context<PaletteState>| {
        let source_for_sub = source.clone();
        let sub = cx.subscribe(&input, move |state: &mut PaletteState, input, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Change) {
                let query = input.read(cx).value().to_string();
                state.items = source_for_sub.update(cx, |s, cx| s.items(&query, cx));
                state.selected = source_for_sub.read(cx).initial(&query, &state.items);
                state.query = query;
                cx.notify();
            }
        });
        // A value a side panel wrote into the field (no typing event) is searched for all the same.
        let source_for_value = source.clone();
        let typed = cx.observe(&input, move |state: &mut PaletteState, input, cx| {
            let query = input.read(cx).value().to_string();
            if query != state.query {
                state.items = source_for_value.update(cx, |s, cx| s.items(&query, cx));
                state.selected = source_for_value.read(cx).initial(&query, &state.items);
                state.query = query;
                cx.notify();
            }
        });
        let ready = cx.observe(&source, |state: &mut PaletteState, source, cx| {
            let query = state.query.clone();
            if let Some(items) = source.update(cx, |s, cx| s.ready(&query, cx)) {
                state.selected = source.read(cx).initial(&query, &items);
                state.items = items;
            }
            // A side panel may have changed under it.
            cx.notify();
        });
        let items = source.update(cx, |s, cx| s.items(&initial, cx));
        let selected = source.read(cx).initial(&initial, &items);
        PaletteState {
            input: input.clone(),
            query: initial.to_string(),
            items,
            selected,
            scroll: gpui_kit::UniformListScrollHandle::new(),
            _sub: sub,
            _ready: ready,
            _typed: typed,
        }
    });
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
    window.open_dialog(cx, move |dialog: KitDialog, window, cx| {
        let p = Theme::get(cx).palette;
        let typed = state.read(cx).query.clone();
        let side = source.update(cx, |s, cx| s.side(&typed, window, cx));
        let st = state.read(cx);
        let count = st.items.len();
        let footer = source.read(cx).footer(&st.query, &st.items);
        let list_state = state.clone();
        let scroll = st.scroll.clone();
        let click_source = source.clone();
        let state_keys = state.clone();
        let accept_source = source.clone();
        let enter_source = source.clone();
        let list = uniform_list("palette-items", count, move |range, _, cx| {
            let p = Theme::get(cx).palette;
            let st = list_state.read(cx);
            range
                .map(|i| {
                    let source = click_source.clone();
                    render_item(i, &st.items[i], st.selected == Some(i), &p, move |window, cx| {
                        let source = source.clone();
                        window.close_dialog(cx);
                        window.defer(cx, move |window, cx| source.update(cx, |s, cx| s.run(i, window, cx)));
                    })
                })
                .collect::<Vec<AnyElement>>()
        })
        .track_scroll(&scroll)
        .h(px(46. * (if side.is_some() { PAGE } else { count.min(PAGE) } as f32).max(1.)));
        let width = if side.is_some() { 880. } else { 600. };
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
                        window.close_dialog(cx);
                    }
                    return;
                }
                list_keys(&state_keys, event, cx)
            })
            .child(crate::field::SearchField::new(&st.input))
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
            .child(
                div()
                    .mt(px(6.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(p.border.hsla())
                    .text_size(px(12.))
                    .text_color(p.subtle.hsla())
                    .child(footer),
            );
        // Enter is the dialog's own confirm key, so the selected item runs from on_ok.
        let ok_state = state.clone();
        let ok_source = source.clone();
        let close_source = source.clone();
        dialog
            .entrance(DialogEntrance::FadeSlide)
            .w(px(width))
            .close_button(false)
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

/// The palette's rows as it draws them, without the dialog (the gallery's story).
pub(crate) fn preview(items: &[PaletteItem], selected: Option<usize>, cx: &App) -> AnyElement {
    let p = Theme::get(cx).palette;
    div()
        .w(px(600.))
        .flex()
        .flex_col()
        .children(items.iter().enumerate().map(|(i, item)| render_item(i, item, selected == Some(i), &p, |_, _| {})))
        .into_any_element()
}

fn render_item(
    index: usize,
    item: &PaletteItem,
    selected: bool,
    p: &crate::theme::Palette,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    if item.header {
        return div()
            .id(("palette-item", index))
            .role(Role::Heading)
            .aria_label(item.title.clone())
            .test_support()
            .w_full()
            .h(px(46.))
            .px(px(12.))
            .pb(px(6.))
            .flex()
            .items_end()
            .text_size(px(12.))
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(p.subtle.hsla())
            .child(item.title.clone())
            .into_any_element();
    }
    let disabled = item.disabled.is_some();
    let detail = item.disabled.clone().unwrap_or_else(|| item.detail.clone());
    let mono = crate::tokens::Text::Mono.metrics().3.family();
    let mut title = div().font_weight(gpui_kit::FontWeight::MEDIUM).text_color(p.fg.hsla()).child(item.title.clone());
    if item.mono {
        title = title.font_family(mono);
    }
    let mut row = div()
        .id(("palette-item", index))
        .role(Role::ListItem)
        .aria_label(item.title.clone())
        .aria_selected(selected)
        .test_support()
        .w_full()
        .h(px(46.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(4.))
        .child(div().w(px(14.)).flex_none().children(item.current.then(|| Icon::Check.small())))
        .children(item.glyph.clone().map(|g| {
            let color = item.glyph_kind.map_or(p.subtle, |k| p.kind(k));
            div().w(px(22.)).flex_none().text_size(px(12.)).text_color(color.hsla()).child(g)
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(title)
                .child(div().truncate().text_size(px(12.)).line_height(px(16.)).text_color(p.subtle.hsla()).child(detail)),
        )
        .children(item.badge.clone().map(Badge::new))
        .children(item.shortcut.clone().map(Kbd::new));
    if disabled {
        row = row.opacity(0.5);
    } else {
        let hover = p.hover.hsla();
        row = row.cursor_pointer().hover(move |s| s.bg(hover)).on_click(move |_, window, cx| run(window, cx));
    }
    if selected {
        row = row.bg(p.accent.with_alpha(0.15).hsla()).border_l_2().border_color(p.accent.hsla());
    }
    row.into_any_element()
}
