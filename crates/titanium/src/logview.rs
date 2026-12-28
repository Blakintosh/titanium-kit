//! L3 `LogView`: a virtualised, colour-run log over any `LogSource`. Only the visible rows are built, so
//! scrolling and appending cost the same at 10 lines or a million. The text selects like a read-only text box.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, HighlightStyle, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, StyledText, TestSupportExt, TextLayout, UniformListScrollHandle,
    Window, div, px, uniform_list,
};

use gpui_kit::base::input::{Copy, SelectAll};

use gpui_kit::prelude::FluentBuilder as _;

use crate::focus::FocusRing as _;
use crate::hscroll::{BAR, HScroll, HScrollBar, NOTCH, measure, wheel_catcher};
use crate::theme::{Palette, Theme};
use crate::tokens::Text;

/// The log colours BO3 output uses (`^1`–`^7`), mapped onto the theme's roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogTone {
    /// `^1` red.
    Danger,
    /// `^2` green.
    Positive,
    /// `^3` yellow.
    Caution,
    /// `^4` blue.
    Blue,
    /// `^5` cyan: commands echoed.
    Accent,
    /// `^6` magenta.
    Magenta,
    /// `^7` white.
    Bright,
}

impl LogTone {
    fn oklch(self, p: &Palette) -> crate::color::Oklch {
        match self {
            LogTone::Danger => p.danger,
            LogTone::Positive => p.positive,
            LogTone::Caution => p.caution,
            LogTone::Blue => crate::color::Oklch { l: p.accent.l, c: 0.10, h: 250.0, alpha: 1.0 },
            LogTone::Accent => p.accent,
            LogTone::Magenta => crate::color::Oklch { l: p.accent.l, c: 0.11, h: 340.0, alpha: 1.0 },
            LogTone::Bright => p.fg,
        }
    }

    fn hsla(self, p: &Palette) -> gpui_kit::Hsla {
        self.oklch(p).hsla()
    }
}

/// A shown row: its 1-based line number, its text, and its coloured runs (byte ranges).
pub type LogRow = (usize, SharedString, Vec<(Range<usize>, LogTone)>);

/// What the log view reads. Implemented by the app over its log store.
pub trait LogSource: 'static {
    /// Rows to show (after filtering), including a provisional partial line.
    fn row_count(&self) -> usize;
    /// The text of a shown row, its 1-based line number, and its coloured runs (byte ranges).
    fn row(&self, row: usize) -> Option<LogRow>;
    /// One line shown when there are no rows ("No build output yet…").
    fn placeholder(&self) -> Option<SharedString>;
    /// The most characters any line has: how far the log scrolls sideways.
    fn longest(&self) -> usize;
    /// What the shown rows were searched for (empty: nothing). Each match is marked, and scrolled to sideways.
    fn search(&self) -> &str {
        ""
    }
    /// Whether the filter let this shown row through. One that is only there to say where the next ones are from isn't
    /// picked by the keyboard.
    fn is_match(&self, _row: usize) -> bool {
        true
    }
}

/// A place in the log: a line by its 1-based number (which a filter hiding other lines doesn't change) and a byte
/// offset into its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    line: usize,
    offset: usize,
}

/// The log's selection, kept across frames for the view.
struct LogSelection {
    focus: FocusHandle,
    anchor: Option<Spot>,
    head: Option<Spot>,
    /// A press in the log is held: moving over a row extends to it.
    dragging: bool,
    /// How far the text is scrolled sideways; the line numbers stay.
    across: HScroll,
    /// The sideways bar was up when last drawn.
    bar: bool,
    /// The filter when last drawn (see [`LogPlace`]).
    filter: usize,
    /// The keyboard was on the log when last drawn.
    focused: bool,
}

impl LogSelection {
    /// The selected span, start first; None when nothing (or an empty span) is selected.
    fn span(&self) -> Option<(Spot, Spot)> {
        let (a, h) = (self.anchor?, self.head?);
        (a != h).then(|| if a < h { (a, h) } else { (h, a) })
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        if self.anchor.take().is_some() {
            self.head = None;
            cx.notify();
        }
    }

    fn set(&mut self, anchor: Spot, head: Spot, cx: &mut Context<Self>) {
        if self.anchor != Some(anchor) || self.head != Some(head) {
            self.anchor = Some(anchor);
            self.head = Some(head);
            cx.notify();
        }
    }
}

/// A virtualised log. Its text selects like a read-only text box: press and drag, Shift+click to extend,
/// double-click a word, triple-click a line, Ctrl+A for everything, Ctrl+C to copy.
///
/// It is a Tab stop. Up, Down, Home, End, Page Up and Page Down pick a line, Left and Right scroll a long one.
///
/// # Use when
/// Streaming tool output with BO3 colour codes.
/// # Don't use when
/// Short, static text: use `text`.
#[derive(IntoElement)]
pub struct LogView<S: LogSource> {
    id: SharedString,
    source: Entity<S>,
    place: LogPlace,
    on_number: Option<OnNumber>,
}

/// Where a log is scrolled to, and what it keeps in sight as it grows or as the room it is drawn in changes: its end
/// while it follows the output, else what the user is reading. A smaller room alone leaves a log short of its end, and a
/// larger one can bring the end into sight; neither is the user scrolling. Cheap to clone: clones share the place.
#[derive(Clone)]
pub struct LogPlace {
    scroll: UniformListScrollHandle,
    state: Rc<Cell<Place>>,
}

/// A place [`LogPlace::mark`] remembered.
#[derive(Clone, Copy, Debug)]
pub struct LogMark(Keeps);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Keeps {
    /// Its last line, so new ones are followed.
    End,
    /// This far down, or as near to it as the last line allows.
    At(Pixels),
    /// Nothing: the user scrolls it.
    Free,
}

/// How a log was laid out: its room's height, all its lines' height, and how far down it was scrolled.
#[derive(Clone, Copy, Debug)]
struct Layout {
    room: Pixels,
    content: Pixels,
    down: Pixels,
}

#[derive(Clone, Copy, Debug)]
struct Place {
    keeps: Keeps,
    seen: Option<Layout>,
    /// Counts the filters the log has had: the view starts at the beginning of the lines again for each.
    filters: usize,
}

impl Keeps {
    fn holds(self, at: Layout) -> bool {
        let end = (at.content - at.room).max(px(0.));
        match self {
            Keeps::End => at.down >= end - px(1.),
            Keeps::At(down) => (at.down - down.min(end)).abs() <= px(1.),
            Keeps::Free => false,
        }
    }
}

impl Place {
    /// Takes in how the log is laid out now. Says whether it has to be scrolled back to what it keeps.
    fn look(&mut self, now: Layout) -> bool {
        let was = self.seen.replace(now);
        if let Some(was) = was.filter(|was| was.room != now.room) {
            if self.keeps == Keeps::Free {
                self.keeps = Keeps::At(was.down);
            }
            return !self.keeps.holds(now);
        }
        if !self.keeps.holds(now) {
            self.keeps = if Keeps::End.holds(now) { Keeps::End } else { Keeps::Free };
        }
        false
    }
}

impl Default for LogPlace {
    fn default() -> Self {
        LogPlace {
            scroll: UniformListScrollHandle::new(),
            state: Rc::new(Cell::new(Place { keeps: Keeps::End, seen: None, filters: 0 })),
        }
    }
}

impl LogPlace {
    /// Call when lines were added: the next draw shows the end if the log follows it.
    pub fn grew(&self) {
        self.look();
        self.go();
    }

    /// Call as the room is about to change, so its first draw is already in place.
    pub fn keep(&self) {
        self.look();
        let mut place = self.state.get();
        if let (Keeps::Free, Some(seen)) = (place.keeps, place.seen) {
            place.keeps = Keeps::At(seen.down);
            self.state.set(place);
        }
        self.go();
    }

    /// Call when other lines are shown (a filter, another log): the place kept among the old ones says nothing here.
    pub fn refiltered(&self) {
        let filters = self.state.get().filters + 1;
        self.state.set(Place { keeps: Keeps::Free, seen: None, filters });
    }

    /// Shows the end, and follows it.
    pub fn to_end(&self) {
        self.state.set(Place { keeps: Keeps::End, seen: None, ..self.state.get() });
        self.go();
    }

    /// Shows `row` in the middle.
    pub fn to_row(&self, row: usize) {
        self.state.set(Place { keeps: Keeps::Free, seen: None, ..self.state.get() });
        self.scroll.scroll_to_item_strict(row, gpui_kit::ScrollStrategy::Center);
    }

    /// Where it is now, for [`Self::back_to`] once a filter over the same lines is gone.
    #[must_use]
    pub fn mark(&self) -> LogMark {
        self.look();
        let place = self.state.get();
        LogMark(match (place.keeps, place.seen) {
            (Keeps::Free, Some(seen)) => Keeps::At(seen.down),
            (keeps, _) => keeps,
        })
    }

    /// Goes back to a marked place: the end as it is now, if the log followed it then.
    pub fn back_to(&self, mark: LogMark) {
        self.state.set(Place { keeps: mark.0, seen: None, ..self.state.get() });
        self.go();
    }

    fn go(&self) {
        use gpui_kit::base::ScrollbarHandle as _;
        match self.state.get().keeps {
            Keeps::End => self.scroll.scroll_to_bottom(),
            Keeps::At(down) => self.scroll.set_offset(gpui_kit::point(self.scroll.offset().x, -down)),
            Keeps::Free => {}
        }
    }

    /// See [`Place::look`].
    fn look(&self) -> bool {
        use gpui_kit::base::ScrollbarHandle as _;
        let room = self.scroll.viewport_bounds().size.height;
        if room <= px(0.) {
            return false;
        }
        let mut place = self.state.get();
        let moved = place.look(Layout { room, content: self.scroll.content_size().height, down: -self.scroll.offset().y });
        self.state.set(place);
        moved
    }

    /// Looks once the list has been laid out, each time it is.
    fn watch(&self) -> impl IntoElement + use<> {
        let place = self.clone();
        gpui_kit::canvas(
            move |_, window: &mut Window, _: &mut App| {
                if place.look() {
                    place.go();
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_0()
    }

    /// The first row wholly in sight, and how many rows fit.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn rows(&self) -> (usize, usize) {
        use gpui_kit::base::ScrollbarHandle as _;
        let rows = |height: Pixels| (height / Text::Mono.metrics().1).max(0.);
        (rows(-self.scroll.offset().y).ceil() as usize, (rows(self.scroll.viewport_bounds().size.height) as usize).max(1))
    }
}

/// Called with a line's 1-based number.
type OnNumber = Rc<dyn Fn(usize, &mut Window, &mut App)>;

impl<S: LogSource> LogView<S> {
    pub fn new(id: impl Into<SharedString>, source: &Entity<S>, place: &LogPlace) -> Self {
        LogView { id: id.into(), source: source.clone(), place: place.clone(), on_number: None }
    }

    /// Makes the line numbers links: a filtered log's go to the line among the others, and so does Enter on the
    /// picked line. Tab picks the first line in sight when none is.
    pub fn on_number(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_number = Some(Rc::new(handler));
        self
    }
}

impl<S: LogSource> RenderOnce for LogView<S> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = Theme::get(cx).palette;
        let (size, line, _, face) = Text::Mono.metrics();
        let selection = window.use_keyed_state(SharedString::from(format!("{}-selection", self.id)), cx, |_, cx| LogSelection {
            focus: cx.focus_handle(),
            anchor: None,
            head: None,
            dragging: false,
            across: HScroll::new(),
            bar: false,
            filter: 0,
            focused: false,
        });
        let count = self.source.read(cx).row_count();
        let columns = Columns { char: char_width(size, face.family(), cx), gutter: digits(count).max(3) as f32 * 8.0 + 22.0 };
        let filtered = self.on_number.is_some();
        self.settle(&selection, count, &columns, filtered, window, cx);
        let source = self.source.read(cx);
        // What a screen reader says as the keys move from line to line.
        let picked = selection.read(cx).head.and_then(|h| source.row(first_row_from(source, h.line)));
        let container = div()
            .id(self.id.clone())
            .role(Role::Log)
            .aria_label("Build output")
            .when_some(picked, |d, (line, text, _)| d.aria_value(format!("Line {line}: {text}")))
            .test_support()
            .size_full()
            .bg(palette.sunken.hsla())
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(palette.fg.hsla());
        if count == 0 {
            let placeholder = source.placeholder().unwrap_or_default();
            return container
                .px(px(14.))
                .py(px(8.))
                .text_color(palette.subtle.hsla())
                .font_family(Text::Body.family())
                .child(placeholder)
                .into_any_element();
        }
        let entity = self.source.clone();
        let (gutter, content) = (columns.gutter, columns.content(source.longest()));
        let (across, bar) = (selection.read(cx).across.clone(), selection.read(cx).bar);
        let focus = selection.read(cx).focus.clone().tab_index(0).tab_stop(true);
        let rows_selection = selection.clone();
        let on_number = self.on_number;
        let by_key = pick_by_key(on_number.clone(), selection.clone(), self.source.clone(), self.place.clone(), columns);
        let end_drag = {
            let selection = selection.clone();
            move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| selection.update(cx, |s, _| s.dragging = false)
        };
        container
            .flex()
            .flex_col()
            .pt(px(6.))
            .when(!bar, |d| d.pb(px(6.)))
            .track_focus(&focus)
            .focus_ring(cx)
            .on_key_down(by_key)
            .cursor_text()
            // A press below the last line: focus, nothing selected. A press on a line stops before here.
            .on_mouse_down(MouseButton::Left, {
                let selection = selection.clone();
                move |_, window, cx| {
                    selection.update(cx, |s, cx| {
                        s.focus.focus(window, cx);
                        s.clear(cx);
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, end_drag.clone())
            .on_mouse_up_out(MouseButton::Left, end_drag)
            // Bound in the log's own context (`bind_keys`), so they win over an app's Ctrl+A while the log has focus.
            .key_context(KEY_CONTEXT)
            .on_action({
                let (selection, source) = (selection.clone(), self.source.clone());
                move |_: &Copy, _, cx| {
                    if let Some(span) = selection.read(cx).span() {
                        let text = selected_text(source.read(cx), span);
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
            })
            .on_action({
                let (selection, source) = (selection.clone(), self.source.clone());
                move |_: &SelectAll, _, cx| {
                    if let Some((first, last)) = ends(source.read(cx)) {
                        selection.update(cx, |s, cx| s.set(first, last, cx));
                    }
                }
            })
            .child(crate::list::with_scrollbar(
                uniform_list(SharedString::from(format!("{}-rows", self.id)), count, move |range, _, cx| {
                    let palette = Theme::get(cx).palette;
                    let span = rows_selection.read(cx).span();
                    let source = entity.read(cx);
                    let offset = rows_selection.read(cx).across.offset();
                    let search = needle(source.search());
                    range
                        .filter_map(|row| source.row(row))
                        .map(|(number, text, runs)| {
                            let hits = hits(&text, &search);
                            let row = Row { number, text, runs, hits, selected: span.and_then(|s| selected_in(s, number)) };
                            render_row(row, gutter, offset, &palette, &rows_selection, on_number.clone())
                        })
                        .collect::<Vec<AnyElement>>()
                })
                .size_full()
                .track_scroll(&self.place.scroll),
                &self.place.scroll,
            ).child(self.place.watch()).child(div().absolute().top_0().bottom_0().left(px(gutter)).right(px(10.)).child(measure(across.clone(), content)))
            .child(wheel_catcher(across.clone())))
            .when(bar, |d| d.child(div().flex_none().flex().h(px(BAR)).pl(px(gutter)).pr(px(10.)).child(HScrollBar::new(SharedString::from(format!("{}-across", self.id)), &across))))
            .into_any_element()
    }
}

impl<S: LogSource> LogView<S> {
    /// Brings what the view keeps between frames in line with the rows it is about to draw.
    fn settle(&self, selection: &Entity<LogSelection>, count: usize, columns: &Columns, filtered: bool, window: &mut Window, cx: &mut App) {
        let source = self.source.read(cx);
        let kept = selection.read(cx);
        // The line the keyboard is on goes with the rows: a filter that hides it, or a cleared log, unpicks it.
        let picked = kept.head.map(|h| (h.line, first_row_from(source, h.line)));
        let lost = picked.is_some_and(|(line, row)| source.row(row).is_none_or(|(n, _, _)| n != line));
        let (top, fit) = self.place.rows();
        // Fewer rows than when last laid out bring the list back up.
        let top = first_match(source, top.min(count.saturating_sub(fit)));
        let focused = kept.focus.is_focused(window);
        let by_key = filtered && focused && window.last_input_was_keyboard();
        let pick = (by_key && (lost || picked.is_none())).then(|| source.row(top)).flatten();
        // Coming back to a picked line that has moved out of sight shows it.
        let back = picked.map(|(_, row)| row).filter(|_| by_key && !lost && !kept.focused);
        let filter = self.place.state.get().filters;
        let new_filter = filter != kept.filter;
        let hit = new_filter.then(|| source.row(top)).flatten().and_then(|(_, text, _)| {
            hits(&text, &needle(source.search())).first().map(|h| columns.span(&text, h))
        });
        let bar = count > 0 && kept.across.viewport() > 0. && columns.content(source.longest()) > kept.across.viewport() + 0.5;
        if let Some(row) = back {
            self.place.scroll.scroll_to_item(row, gpui_kit::ScrollStrategy::Nearest);
        }
        selection.update(cx, |s, _| {
            if lost {
                (s.anchor, s.head) = (None, None);
            }
            if let Some((line, text, _)) = pick {
                (s.anchor, s.head) = (Some(Spot { line, offset: 0 }), Some(Spot { line, offset: text.len() }));
            }
            if new_filter {
                s.across.reset();
                if let Some((left, width)) = hit {
                    s.across.reveal(left, width);
                }
            }
            (s.filter, s.focused, s.bar) = (filter, focused, bar);
        });
    }
}

/// Where a character is across a line. The log's face is monospaced.
#[derive(Clone, Copy)]
struct Columns {
    char: f32,
    gutter: f32,
}

impl Columns {
    /// How wide a line of `chars` is, with a little room after it.
    fn content(&self, chars: usize) -> f32 {
        chars as f32 * self.char + 14.
    }

    /// Where `part` of `text` starts and how wide it is, with a few characters either side for context.
    fn span(&self, text: &str, part: &Range<usize>) -> (f32, f32) {
        const CONTEXT: usize = 4;
        let count = |to: usize| text.get(..to).map_or(0, |t| t.chars().count());
        let (from, to) = (count(part.start).saturating_sub(CONTEXT), count(part.end) + CONTEXT);
        (from as f32 * self.char, (to - from) as f32 * self.char)
    }
}

/// How wide one character of the log's face is.
fn char_width(size: Pixels, family: &'static str, cx: &App) -> f32 {
    let text = cx.text_system();
    let font = text.resolve_font(&gpui_kit::font(family));
    text.advance(font, size, '0').map_or(size * 0.6, |a| a.width).into()
}

/// A search as the characters [`hits`] compares.
fn needle(search: &str) -> Vec<char> {
    search.chars().flat_map(char::to_lowercase).collect()
}

/// Where `needle` is in `text`, whatever the case.
fn hits(text: &str, needle: &[char]) -> Vec<Range<usize>> {
    let end_of = |start: usize| {
        let mut left = needle;
        for (i, c) in text[start..].char_indices() {
            for lower in c.to_lowercase() {
                left = left.strip_prefix(&[lower])?;
                if left.is_empty() {
                    return Some(start + i + c.len_utf8());
                }
            }
        }
        None
    };
    let mut found: Vec<Range<usize>> = Vec::new();
    for (start, _) in text.char_indices() {
        if found.last().is_none_or(|h| h.end <= start) && let Some(end) = end_of(start) {
            found.push(start..end);
        }
    }
    found
}

/// The keys pick a shown line, Left and Right scroll it sideways, and Enter opens the picked one among the others.
fn pick_by_key<S: LogSource>(
    open: Option<OnNumber>,
    selection: Entity<LogSelection>,
    source: Entity<S>,
    place: LogPlace,
    columns: Columns,
) -> impl Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let k = &event.keystroke;
        if k.modifiers.modified() {
            return;
        }
        let picked = selection.read(cx).head.map(|h| h.line);
        let log = source.read(cx);
        let count = log.row_count();
        // From nothing picked, the first key takes a line already in sight.
        let (top, fit) = place.rows();
        let page = fit.max(2) - 1;
        let show = |row: usize| place.scroll.scroll_to_item(row, gpui_kit::ScrollStrategy::Nearest);
        let at = picked.map(|line| first_row_from(log, line));
        let row = match k.key.as_str() {
            "down" => at.map_or(top, |r| r + 1),
            "up" => at.map_or(top, |r| r.saturating_sub(1)),
            "pagedown" => at.unwrap_or(top) + page,
            "pageup" => at.unwrap_or(top).saturating_sub(page),
            "home" => 0,
            "end" => count,
            "left" | "right" => {
                cx.stop_propagation();
                if selection.read(cx).across.scroll_by(if k.key == "left" { -NOTCH } else { NOTCH }) {
                    window.refresh();
                }
                return;
            }
            "enter" => {
                if let (Some(line), Some(at), Some(open)) = (picked, at, &open) {
                    cx.stop_propagation();
                    if (top..top + fit).contains(&at) {
                        open(line, window, cx);
                    } else {
                        // Only a line the user can see is opened.
                        show(at);
                        window.refresh();
                    }
                }
                return;
            }
            _ => return,
        };
        let row = row.min(count.saturating_sub(1));
        // A heading isn't a match: the keys pass over it, and going up shows it with the match below it.
        let heading = |row: usize| !log.is_match(row);
        let (row, sight) = match row.checked_sub(1) {
            _ if !heading(row) => (row, row.checked_sub(1).filter(|&above| heading(above)).unwrap_or(row)),
            Some(above) if k.key == "up" || k.key == "pageup" => (above, above),
            _ => (first_match(log, row), row),
        };
        let Some((line, text, _)) = log.row(row) else { return };
        let hit = hits(&text, &needle(log.search())).first().map(|h| columns.span(&text, h));
        cx.stop_propagation();
        if let Some((left, width)) = hit {
            selection.read(cx).across.reveal(left, width);
        }
        // A blank line has no text to mark, but it is still where the keyboard is.
        selection.update(cx, |s, cx| s.set(Spot { line, offset: 0 }, Spot { line, offset: text.len() }, cx));
        show(if at.is_some_and(|at| at < row) { row } else { sight });
    }
}

/// The first match at or after `row`: each heading has one after it.
fn first_match<S: LogSource>(source: &S, row: usize) -> usize {
    (row..source.row_count()).find(|&row| source.is_match(row)).unwrap_or(row)
}

/// The first shown row at or after line `line`: line numbers rise down the rows, so it is found by halving.
fn first_row_from<S: LogSource>(source: &S, line: usize) -> usize {
    let (mut lo, mut hi) = (0, source.row_count());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match source.row(mid) {
            Some((number, _, _)) if number < line => lo = mid + 1,
            _ => hi = mid,
        }
    }
    lo
}

/// The key context a focused log adds, for its Ctrl+A and Ctrl+C.
const KEY_CONTEXT: &str = "LogView";

/// The log's keys. `titanium::init` binds them.
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        gpui_kit::KeyBinding::new("ctrl-a", SelectAll, Some(KEY_CONTEXT)),
        gpui_kit::KeyBinding::new("ctrl-c", Copy, Some(KEY_CONTEXT)),
    ]);
}

/// One shown row and the part of it that's selected.
struct Row {
    number: usize,
    text: SharedString,
    runs: Vec<(Range<usize>, LogTone)>,
    /// The parts the search matched.
    hits: Vec<Range<usize>>,
    selected: Option<Range<usize>>,
}

/// The part of line `number` that `span` covers; `usize::MAX` stands for "to the end of the line".
fn selected_in((start, end): (Spot, Spot), number: usize) -> Option<Range<usize>> {
    if number < start.line || number > end.line {
        return None;
    }
    let from = if number == start.line { start.offset } else { 0 };
    let to = if number == end.line { end.offset } else { usize::MAX };
    Some(from..to)
}

/// The first and last places in the log, for Ctrl+A.
fn ends<S: LogSource>(source: &S) -> Option<(Spot, Spot)> {
    let (first, _, _) = source.row(0)?;
    let (last, text, _) = source.row(source.row_count().checked_sub(1)?)?;
    Some((Spot { line: first, offset: 0 }, Spot { line: last, offset: text.len() }))
}

/// The selected text, one line per shown row. Rows a filter hides aren't copied.
fn selected_text<S: LogSource>(source: &S, span: (Spot, Spot)) -> String {
    let mut lines = Vec::new();
    for row in first_row_from(source, span.0.line)..source.row_count() {
        let Some((number, text, _)) = source.row(row) else { break };
        let Some(part) = selected_in(span, number) else { break };
        let end = part.end.min(text.len());
        lines.push(text.get(part.start.min(end)..end).unwrap_or_default().to_string());
    }
    lines.join("\r\n")
}

/// The run of word characters around `offset`, or the one character there when it isn't one.
fn word_at(text: &str, offset: usize) -> Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let offset = (0..=offset.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    let (before, after) = text.split_at(offset);
    let start = before.char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(offset, |(i, _)| i);
    let end = after.char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| offset + i);
    if start == end {
        return offset..after.chars().next().map_or(offset, |c| offset + c.len_utf8());
    }
    start..end
}

/// The character boundary nearest `position` in a laid-out line (Kit's hit test picks the character under it).
fn offset_at(layout: &TextLayout, text: &str, position: Point<Pixels>) -> usize {
    let at = layout.index_for_position(position).unwrap_or_else(|i| i).min(text.len());
    let Some(c) = text.get(at..).and_then(|rest| rest.chars().next()) else { return text.len() };
    let next = at + c.len_utf8();
    match (layout.position_for_index(at), layout.position_for_index(next)) {
        (Some(a), Some(b)) if position.x > a.x + (b.x - a.x) / 2. => next,
        _ => at,
    }
}

/// Colour runs, the search's matches and the selection's background as one list of non-overlapping highlights.
fn highlights(row: &Row, p: &Palette) -> Vec<(Range<usize>, HighlightStyle)> {
    let (len, runs, selected) = (row.text.len(), &row.runs, row.selected.clone());
    let selected = selected.map(|s| s.start.min(len)..s.end.min(len)).filter(|s| s.start < s.end);
    let mut cuts = vec![0, len];
    cuts.extend(runs.iter().flat_map(|(r, _)| [r.start.min(len), r.end.min(len)]));
    cuts.extend(selected.iter().flat_map(|s| [s.start, s.end]));
    cuts.extend(row.hits.iter().flat_map(|h| [h.start, h.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let (background, found) = (p.accent.with_alpha(0.30).hsla(), p.fg.with_alpha(0.18).hsla());
    cuts.windows(2)
        .filter_map(|w| {
            let (a, b) = (w[0], w[1]);
            let color = runs.iter().find(|(r, _)| r.start <= a && b <= r.end).map(|(_, tone)| tone.hsla(p));
            let background_color = selected.as_ref().filter(|s| s.start <= a && b <= s.end).map(|_| background);
            let hit = row.hits.iter().any(|h| h.start <= a && b <= h.end).then_some(found);
            let background_color = background_color.or(hit);
            (color.is_some() || background_color.is_some()).then(|| (a..b, HighlightStyle { color, background_color, ..Default::default() }))
        })
        .collect()
}

fn render_row(row: Row, gutter: f32, offset: f32, p: &Palette, selection: &Entity<LogSelection>, on_number: Option<OnNumber>) -> AnyElement {
    let marks = highlights(&row, p);
    let Row { number, text, runs, .. } = row;
    let line_color = runs.first().filter(|(r, _)| r.start == 0 && r.end == text.len()).map(|(_, tone)| tone.hsla(p));
    let styled = StyledText::new(text.clone()).with_highlights(marks);
    let layout = styled.layout().clone();
    let press = {
        let (selection, layout, text) = (selection.clone(), layout.clone(), text.clone());
        move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            let offset = offset_at(&layout, &text, event.position);
            let at = |offset| Spot { line: number, offset };
            cx.stop_propagation();
            selection.update(cx, |s, cx| {
                s.focus.focus(window, cx);
                s.dragging = true;
                match (event.click_count, s.anchor) {
                    (1, Some(anchor)) if event.modifiers.shift => s.set(anchor, at(offset), cx),
                    (1, _) => s.set(at(offset), at(offset), cx),
                    (2, _) => {
                        let word = word_at(&text, offset);
                        s.set(at(word.start), at(word.end), cx);
                    }
                    _ => s.set(at(0), at(text.len()), cx),
                }
            });
        }
    };
    let drag = {
        let selection = selection.clone();
        move |event: &MouseMoveEvent, _: &mut Window, cx: &mut App| {
            if event.pressed_button != Some(MouseButton::Left) || !selection.read(cx).dragging {
                return;
            }
            let head = Spot { line: number, offset: offset_at(&layout, &text, event.position) };
            selection.update(cx, |s, cx| {
                if let Some(anchor) = s.anchor {
                    s.set(anchor, head, cx);
                }
            });
        }
    };
    div()
        .flex()
        .w_full()
        .whitespace_nowrap()
        .on_mouse_down(MouseButton::Left, press)
        .on_mouse_move(drag)
        .child(
            div()
                .flex_none()
                .w(px(gutter))
                .pr(px(14.))
                .flex()
                .justify_end()
                .text_color(line_color.map(|c| c.opacity(0.7)).unwrap_or_else(|| p.subtle.hsla()))
                .map(|d| match on_number {
                    None => d.child(number.to_string()),
                    Some(open) => d.child(
                        div()
                            .id(("log-line", number))
                            .role(Role::Link)
                            .aria_label(format!("Show line {number} in context"))
                            .test_support()
                            .cursor_pointer()
                            .underline()
                            .tooltip(|window, cx| crate::tooltip::view("Show in context (Enter)", window, cx))
                            .hover(|s| s.text_color(p.fg.hsla()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, window, cx| open(number, window, cx))
                            .child(number.to_string()),
                    ),
                }),
        )
        .child(div().flex_1().min_w_0().overflow_hidden().child(div().flex().ml(px(-offset)).child(div().flex_none().child(styled))))
        .into_any_element()
}

fn digits(n: usize) -> usize {
    n.to_string().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rows(Vec<(usize, &'static str)>);

    impl LogSource for Rows {
        fn row_count(&self) -> usize {
            self.0.len()
        }
        fn row(&self, row: usize) -> Option<LogRow> {
            self.0.get(row).map(|&(n, t)| (n, SharedString::from(t), Vec::new()))
        }
        fn placeholder(&self) -> Option<SharedString> {
            None
        }
        fn longest(&self) -> usize {
            0
        }
    }

    fn spot(line: usize, offset: usize) -> Spot {
        Spot { line, offset }
    }

    #[test]
    fn a_word_is_the_run_of_word_characters_around_the_press() {
        assert_eq!(word_at("Linking zm_fake.ff", 10), 8..15);
        assert_eq!(word_at("Linking zm_fake.ff", 15), 8..15, "a press at a word's end takes that word");
        assert_eq!(word_at("a . b", 2), 2..3, "punctuation selects itself");
        assert_eq!(word_at("abc", 3), 0..3);
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn copying_takes_the_shown_rows_between_the_ends() {
        // Line 3 is filtered out: rows are lines 1, 2, 4, 5.
        let rows = Rows(vec![(1, "one"), (2, "two"), (4, "four"), (5, "five")]);
        assert_eq!(selected_text(&rows, (spot(2, 1), spot(4, 2))), "wo\r\nfo");
        assert_eq!(selected_text(&rows, (spot(3, 0), spot(5, 99))), "four\r\nfive", "an end on a hidden line still copies");
        assert_eq!(ends(&rows), Some((spot(1, 0), spot(5, 4))));
    }

    #[test]
    fn a_search_marks_every_match_whatever_its_case() {
        assert_eq!(hits("-Release then -release", &needle("-RELEASE")), vec![0..8, 14..22]);
        assert_eq!(hits("aaa", &needle("aa")), vec![0..2], "matches don't overlap");
        assert_eq!(hits("Über über", &needle("ü")), vec![0..2, 6..8]);
        assert!(hits("anything", &needle("")).is_empty());
    }

    #[test]
    fn a_log_keeps_its_place_until_the_user_scrolls() {
        let at = |room: f32, down: f32| Layout { room: px(room), content: px(1800.), down: px(down) };
        let mut place = Place { keeps: Keeps::End, seen: None, filters: 0 };
        assert!(!place.look(at(200., 1600.)));
        // Following: a larger room and back is still at the end, though the smaller one is drawn short of it first.
        assert!(!place.look(at(900., 900.)));
        assert!(place.look(at(200., 900.)), "it goes back to the end");
        assert!(!place.look(at(200., 1600.)));
        // Scrolled up, then again a larger room, which the end fits in, and back.
        assert!(!place.look(at(200., 1420.)));
        assert!(!place.look(at(900., 900.)), "as near to it as the end allows");
        assert!(!place.look(at(900., 900.)));
        assert_eq!(place.keeps, Keeps::At(px(1420.)), "the end in sight isn't following it");
        assert!(place.look(at(200., 900.)));
        assert!(!place.look(at(200., 1420.)));
        // Scrolling lets go of it; scrolling to the end follows again.
        assert!(!place.look(at(200., 1000.)));
        assert_eq!(place.keeps, Keeps::Free);
        assert!(!place.look(at(200., 1600.)));
        assert_eq!(place.keeps, Keeps::End);
    }

    /// WCAG 2 contrast ratio of two opaque colours.
    fn ratio(a: crate::color::Oklch, b: crate::color::Oklch) -> f32 {
        let lum = |c: crate::color::Oklch| {
            let [r, g, b] = c.srgb().map(|v| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn every_tone_reads_at_aa_on_the_well_in_every_theme() {
        // The log is a sunken well, the darkest surface in a dark theme: each colour must still read at 4.5:1 on it.
        let tones = [LogTone::Danger, LogTone::Positive, LogTone::Caution, LogTone::Blue, LogTone::Accent, LogTone::Magenta, LogTone::Bright];
        for (id, p) in crate::theme::palettes() {
            for tone in tones {
                let r = ratio(tone.oklch(p), p.sunken);
                assert!(r >= 4.5, "{tone:?} in {id:?} is {r:.2}:1 on the well");
            }
        }
    }

    #[test]
    fn the_selection_cuts_colour_runs_without_overlap() {
        let p = crate::theme::palettes()[&crate::theme::ThemeId::Graphite];
        let runs = [(0..4, LogTone::Danger)];
        let row = |hits, selected| Row { number: 1, text: "errored!".into(), runs: runs.to_vec(), hits, selected };
        let h = highlights(&row(Vec::new(), Some(2..6)), &p);
        let ranges: Vec<_> = h.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![0..2, 2..4, 4..6]);
        assert!(h[1].1.color.is_some() && h[1].1.background_color.is_some());
        assert!(h[2].1.color.is_none() && h[2].1.background_color.is_some());
        let h = highlights(&row(vec![5..7], Some(2..6)), &p);
        assert_eq!(h[4].0, 6..7);
        assert_ne!(h[3].1.background_color, h[4].1.background_color, "a match is marked apart from the selection");
    }
}
