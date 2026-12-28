//! L3 `LogView`: a virtualised, colour-run log over any `LogSource`. Only the visible rows are built, so
//! scrolling and appending cost the same at 10 lines or a million. The text selects like a read-only text box.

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
/// # Use when
/// Streaming tool output with BO3 colour codes.
/// # Don't use when
/// Short, static text: use `text`.
#[derive(IntoElement)]
pub struct LogView<S: LogSource> {
    id: SharedString,
    source: Entity<S>,
    scroll: UniformListScrollHandle,
    on_number: Option<OnNumber>,
}

/// Where a log is held while the room it is drawn in changes: at its end while it follows the output, else at the
/// line at its top. A smaller room alone leaves a log short of its end, which isn't the user scrolling away.
#[derive(Default)]
pub struct LogPlace {
    /// The room's height when it was last looked at, and whether the log was at its end then.
    seen: Option<(Pixels, bool)>,
}

impl LogPlace {
    /// Whether the log follows its end.
    pub fn follows(&mut self, scroll: &UniformListScrollHandle) -> bool {
        use gpui_kit::base::ScrollbarHandle as _;
        let height = scroll.viewport_bounds().size.height;
        let at_end = scroll.is_scrolled_to_end().unwrap_or(true);
        let follows = at_end || self.seen.is_some_and(|(was, end)| end && was != height);
        self.seen = Some((height, follows));
        follows
    }

    /// Call as the room is about to change: the next draw shows the end again, or the same first line.
    pub fn keep(&mut self, scroll: &UniformListScrollHandle) {
        use gpui_kit::base::ScrollbarHandle as _;
        if self.follows(scroll) {
            scroll.scroll_to_bottom();
            return;
        }
        let (_, line, _, _) = Text::Mono.metrics();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let first = (-scroll.offset().y / line).max(0.).round() as usize;
        scroll.scroll_to_item_strict(first, gpui_kit::ScrollStrategy::Top);
    }
}

/// Called with a line's 1-based number.
type OnNumber = Rc<dyn Fn(usize, &mut Window, &mut App)>;

impl<S: LogSource> LogView<S> {
    pub fn new(id: impl Into<SharedString>, source: &Entity<S>, scroll: &UniformListScrollHandle) -> Self {
        LogView { id: id.into(), source: source.clone(), scroll: scroll.clone(), on_number: None }
    }

    /// Makes the line numbers links: a filtered log's go to the line among the others. The keyboard gets there too:
    /// the log takes a Tab stop, Up and Down pick a line, and Enter opens it.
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
        });
        let count = self.source.read(cx).row_count();
        if count == 0 {
            // A cleared log: the old line numbers will mean new lines.
            selection.update(cx, |s, _| {
                s.anchor = None;
                s.head = None;
            });
        }
        let source = self.source.read(cx);
        let container = div()
            .id(self.id.clone())
            .role(Role::Log)
            .aria_label("Build output")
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
        let gutter = digits(count).max(3) as f32 * 8.0 + 22.0;
        let focus = selection.read(cx).focus.clone().tab_index(0).tab_stop(self.on_number.is_some());
        let rows_selection = selection.clone();
        let on_number = self.on_number;
        let by_key = on_number.clone().map(|open| pick_by_key(open, selection.clone(), self.source.clone(), self.scroll.clone()));
        let end_drag = {
            let selection = selection.clone();
            move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| selection.update(cx, |s, _| s.dragging = false)
        };
        container
            .py(px(6.))
            .track_focus(&focus)
            .focus_ring(cx)
            .when_some(by_key, |d, key| d.on_key_down(key))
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
                    range
                        .filter_map(|row| source.row(row))
                        .map(|(number, text, runs)| {
                            let row = Row { number, text, runs, selected: span.and_then(|s| selected_in(s, number)) };
                            render_row(row, gutter, &palette, &rows_selection, on_number.clone())
                        })
                        .collect::<Vec<AnyElement>>()
                })
                .size_full()
                .track_scroll(&self.scroll),
                &self.scroll,
            ))
            .into_any_element()
    }
}

/// Up, Down, Home and End pick a shown line, and Enter opens the picked one among the others.
fn pick_by_key<S: LogSource>(
    open: OnNumber,
    selection: Entity<LogSelection>,
    source: Entity<S>,
    scroll: UniformListScrollHandle,
) -> impl Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let k = &event.keystroke;
        if k.modifiers.modified() {
            return;
        }
        let picked = selection.read(cx).head.map(|h| h.line);
        let log = source.read(cx);
        let count = log.row_count();
        let at = picked.map(|line| first_row_from(log, line));
        let row = match k.key.as_str() {
            "down" => at.map_or(0, |r| r + 1),
            "up" => at.map_or(0, |r| r.saturating_sub(1)),
            "home" => 0,
            "end" => count,
            "enter" => {
                if let Some(line) = picked {
                    cx.stop_propagation();
                    open(line, window, cx);
                }
                return;
            }
            _ => return,
        };
        let row = row.min(count.saturating_sub(1));
        let Some((line, text, _)) = log.row(row) else { return };
        cx.stop_propagation();
        // A blank line has no text to mark, but it is still where the keyboard is.
        selection.update(cx, |s, cx| s.set(Spot { line, offset: 0 }, Spot { line, offset: text.len() }, cx));
        scroll.scroll_to_item(row, gpui_kit::ScrollStrategy::Center);
    }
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

/// Colour runs and the selection's background as one list of non-overlapping highlights.
fn highlights(len: usize, runs: &[(Range<usize>, LogTone)], selected: Option<Range<usize>>, p: &Palette) -> Vec<(Range<usize>, HighlightStyle)> {
    let selected = selected.map(|s| s.start.min(len)..s.end.min(len)).filter(|s| s.start < s.end);
    let mut cuts = vec![0, len];
    cuts.extend(runs.iter().flat_map(|(r, _)| [r.start.min(len), r.end.min(len)]));
    cuts.extend(selected.iter().flat_map(|s| [s.start, s.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let background = p.accent.with_alpha(0.30).hsla();
    cuts.windows(2)
        .filter_map(|w| {
            let (a, b) = (w[0], w[1]);
            let color = runs.iter().find(|(r, _)| r.start <= a && b <= r.end).map(|(_, tone)| tone.hsla(p));
            let background_color = selected.as_ref().filter(|s| s.start <= a && b <= s.end).map(|_| background);
            (color.is_some() || background_color.is_some()).then(|| (a..b, HighlightStyle { color, background_color, ..Default::default() }))
        })
        .collect()
}

fn render_row(row: Row, gutter: f32, p: &Palette, selection: &Entity<LogSelection>, on_number: Option<OnNumber>) -> AnyElement {
    let Row { number, text, runs, selected } = row;
    let line_color = runs.first().filter(|(r, _)| r.start == 0 && r.end == text.len()).map(|(_, tone)| tone.hsla(p));
    let styled = StyledText::new(text.clone()).with_highlights(highlights(text.len(), &runs, selected, p));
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
        .child(styled)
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
        let h = highlights(8, &runs, Some(2..6), &p);
        let ranges: Vec<_> = h.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![0..2, 2..4, 4..6]);
        assert!(h[1].1.color.is_some() && h[1].1.background_color.is_some());
        assert!(h[2].1.color.is_none() && h[2].1.background_color.is_some());
    }
}
