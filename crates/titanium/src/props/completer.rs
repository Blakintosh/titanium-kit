//! `Completer`: Qt's `QCompleter` for a text input the app already owns. The input keeps its own change and focus
//! handlers; the completer listens to it, offers the names that start with what was typed, and fills the input on a pick.

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::{Enter, Escape, MoveDown, MoveUp};
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, Window, div, px,
};

use super::popup::{self, LINE};
use crate::field::{TextInput, TextInputEvent};
use crate::theme::Theme;

/// How typed text is compared with a name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchMode {
    /// The name starts with the text (Qt's `MatchStartsWith`).
    #[default]
    Prefix,
    /// The name contains the text.
    Contains,
}

/// What a completer matches and shows. The defaults are `QCompleter`'s: prefix, case-sensitive, 7 rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompleterRules {
    pub mode: MatchMode,
    pub case_sensitive: bool,
    /// Rows shown before the list scrolls.
    pub rows: usize,
}

impl Default for CompleterRules {
    fn default() -> Self {
        CompleterRules { mode: MatchMode::Prefix, case_sensitive: true, rows: 7 }
    }
}

/// The indices of the names that match `typed`, in the order given. Nothing matches an empty box.
pub fn matching<S: AsRef<str>>(names: &[S], typed: &str, rules: CompleterRules) -> Vec<usize> {
    if typed.is_empty() {
        return Vec::new();
    }
    let fold = |s: &str| if rules.case_sensitive { s.to_owned() } else { s.to_lowercase() };
    let typed = fold(typed);
    names
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            let n = fold(n.as_ref());
            match rules.mode {
                MatchMode::Prefix => n.starts_with(&typed),
                MatchMode::Contains => n.contains(&typed),
            }
        })
        .map(|(i, _)| i)
        .collect()
}

/// The highlight after Up (`by` = -1) or Down (+1) over `len` rows. From no highlight Down takes the first row and
/// Up the last; the ends wrap round, as `QCompleter` does by default.
pub fn step(highlight: Option<usize>, by: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match highlight {
        None if by >= 0 => 0,
        None => len - 1,
        Some(i) => (i as isize + by).rem_euclid(len as isize) as usize,
    })
}

/// The first visible row after the list scrolled the least that shows `index`.
pub fn reveal(top: usize, index: usize, len: usize, rows: usize) -> usize {
    let rows = rows.max(1);
    let top = if index < top {
        index
    } else if index >= top + rows {
        index + 1 - rows
    } else {
        top
    };
    top.min(len.saturating_sub(rows))
}

/// What a [`Completer`] tells the app. The input's own events still reach the app as before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompleterEvent {
    /// A suggestion was picked and written into the input.
    Picked(SharedString),
}

struct Open {
    /// Indices into the names.
    hits: Vec<usize>,
    highlight: Option<usize>,
    top: usize,
}

/// A suggestion list for a text input the app owns: typing opens it, ↑↓ move, Enter picks, Esc or a click elsewhere
/// closes. Qt defaults: prefix match, case-sensitive, names in the order given, nothing for an empty box, 7 rows.
///
/// Wrap the input's element with [`Completer::wrap`], which draws the list under it and routes the keys.
///
/// # Use when
/// An existing text input (a dialog's Find box) needs completions and the app already listens to that input.
/// # Don't use when
/// The field is a property that owns its value: use `SuggestField`. A search with described completions: use
/// `SuggestPopup`.
/// # Example
/// ```ignore
/// let completer = cx.new(|cx| Completer::new(&find_input, window, cx));
/// completer.update(cx, |c, cx| c.set_names(names, cx));
/// Completer::wrap(&completer, TextBox::new(&find_input))
/// ```
pub struct Completer {
    input: Entity<TextInput>,
    names: Vec<SharedString>,
    rules: CompleterRules,
    list: Option<Open>,
    /// A pick is writing into the input: not typing.
    writing: bool,
    bounds: Bounds<Pixels>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CompleterEvent> for Completer {}

impl Completer {
    pub fn new(input: &Entity<TextInput>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typing = cx.subscribe_in(input, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| match event {
            TextInputEvent::Change if !this.writing => this.refresh(window, cx),
            TextInputEvent::Blur => this.close(cx),
            _ => {}
        });
        let deactivation = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if !window.is_window_active() {
                this.close(cx);
            }
        });
        Completer {
            input: input.clone(),
            names: Vec::new(),
            rules: CompleterRules::default(),
            list: None,
            writing: false,
            bounds: Bounds::default(),
            _subscriptions: vec![typing, deactivation],
        }
    }

    /// The names to offer, in the order they are listed.
    pub fn set_names(&mut self, names: impl IntoIterator<Item = impl Into<SharedString>>, cx: &mut Context<Self>) {
        self.names = names.into_iter().map(Into::into).collect();
        self.close(cx);
    }

    pub fn set_rules(&mut self, rules: CompleterRules, cx: &mut Context<Self>) {
        self.rules = rules;
        self.close(cx);
    }

    pub fn is_open(&self) -> bool {
        self.list.is_some()
    }

    /// The highlighted row's name, if a row is highlighted.
    pub fn highlighted(&self) -> Option<SharedString> {
        let list = self.list.as_ref()?;
        list.highlight.map(|h| self.names[list.hits[h]].clone())
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let typed = self.input.read(cx).value();
        let hits = if focused { matching(&self.names, &typed, self.rules) } else { Vec::new() };
        // Qt shows no popup when the only match is what is already typed.
        if hits.is_empty() || (hits.len() == 1 && self.names[hits[0]] == typed) {
            self.close(cx);
            return;
        }
        self.list = Some(Open { hits, highlight: None, top: 0 });
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.list.take().is_some() {
            cx.notify();
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rules.rows;
        let Some(list) = self.list.as_mut() else { return };
        let len = list.hits.len();
        list.highlight = step(list.highlight, by, len);
        if let Some(h) = list.highlight {
            list.top = reveal(list.top, h, len, rows);
        }
        cx.notify();
    }

    fn pick(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.list.as_ref().and_then(|l| l.hits.get(row)).map(|&i| self.names[i].clone()) else { return };
        self.close(cx);
        self.writing = true;
        self.input.update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.writing = false;
        cx.emit(CompleterEvent::Picked(name));
    }

    /// The input's element with the list under it and the keys routed: ↑↓ move, Enter picks the highlighted row, Esc
    /// closes. With the list closed (and for Enter, with no row highlighted) the key goes on to the app as if no
    /// completer were there.
    pub fn wrap(this: &Entity<Self>, field: impl IntoElement) -> AnyElement {
        let bounds = this.clone();
        let on = |f: fn(&mut Completer, &mut Window, &mut Context<Completer>) -> bool| {
            let entity = this.clone();
            move |window: &mut Window, cx: &mut App| {
                if !entity.update(cx, |c, cx| f(c, window, cx)) {
                    cx.propagate();
                }
            }
        };
        let down = on(|c, _, cx| c.is_open() && {
            c.step(1, cx);
            true
        });
        let up = on(|c, _, cx| c.is_open() && {
            c.step(-1, cx);
            true
        });
        let enter = on(|c, window, cx| match c.list.as_ref().and_then(|l| l.highlight) {
            Some(row) => {
                c.pick(row, window, cx);
                true
            }
            None => {
                c.close(cx);
                false
            }
        });
        let escape = on(|c, _, cx| c.is_open() && {
            c.close(cx);
            true
        });
        div()
            .id("completer")
            .relative()
            .w_full()
            .on_action(move |_: &MoveDown, window, cx| down(window, cx))
            .on_action(move |_: &MoveUp, window, cx| up(window, cx))
            .on_action(move |_: &Enter, window, cx| enter(window, cx))
            .on_action(move |_: &Escape, window, cx| escape(window, cx))
            .on_prepaint(move |b, _, cx| bounds.update(cx, |c, _| c.bounds = b))
            .child(field)
            .child(this.clone())
            .into_any_element()
    }
}

impl Render for Completer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(list) = self.list.as_ref() else { return div().into_any_element() };
        let p = Theme::get(cx).palette;
        let (_, _, _, mono) = crate::tokens::Text::Mono.metrics();
        let len = list.hits.len();
        let rows = self.rules.rows.max(1);
        let shown = list.top..(list.top + rows).min(len);
        let items: Vec<AnyElement> = shown
            .map(|i| {
                let name = self.names[list.hits[i]].clone();
                let highlighted = list.highlight == Some(i);
                let row = div()
                    .id(("completion", i))
                    .role(Role::ListBoxOption)
                    .aria_label(name.clone())
                    .aria_selected(highlighted)
                    .test_support()
                    .h(px(LINE))
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(8.))
                    .mx(px(4.))
                    .rounded(crate::tokens::Radius::Xs.px())
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().font_family(mono.family()).child(name))
                    // The press must not take the caret out of the input.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.pick(i, window, cx);
                        }),
                    );
                if highlighted { row.bg(p.accent.with_alpha(0.18).hsla()) } else { row.hover(move |s| s.bg(p.hover.hsla())) }
                    .into_any_element()
            })
            .collect();
        let card = popup::card(cx)
            .id("completions")
            .role(Role::ListBox)
            .aria_label("Completions")
            .test_support()
            .w(self.bounds.size.width.max(px(120.)))
            .text_size(px(crate::tokens::Text::Mono.size_px()))
            .text_color(p.fg.hsla())
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // A press in the input itself edits it; the list follows the typing.
                if !this.bounds.contains(&event.position) {
                    this.close(cx);
                }
            }))
            .on_scroll(cx.listener(move |this, event, _, cx| {
                if let Some(list) = this.list.as_mut() {
                    let lines = popup::wheel_lines(event).round() as isize;
                    list.top = (list.top as isize - lines).clamp(0, len.saturating_sub(rows) as isize) as usize;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(div().h(px(len.min(rows) as f32 * LINE)).overflow_hidden().flex().flex_col().children(items));
        popup::below(card).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 5] = ["Wall", "wall_lit", "Floor", "wallpaper", "Stone_wall"];

    #[test]
    fn qt_defaults_are_prefix_case_sensitive_in_model_order() {
        let rules = CompleterRules::default();
        assert_eq!((rules.mode, rules.case_sensitive, rules.rows), (MatchMode::Prefix, true, 7));
        assert_eq!(matching(&NAMES, "wall", rules), vec![1, 3]);
        assert_eq!(matching(&NAMES, "Wall", rules), vec![0]);
        assert_eq!(matching(&NAMES, "F", rules), vec![2]);
    }

    #[test]
    fn an_empty_box_matches_nothing() {
        assert!(matching(&NAMES, "", CompleterRules::default()).is_empty());
        let loose = CompleterRules { mode: MatchMode::Contains, case_sensitive: false, rows: 7 };
        assert!(matching(&NAMES, "", loose).is_empty());
    }

    #[test]
    fn contains_and_case_folding_are_options() {
        let contains = CompleterRules { mode: MatchMode::Contains, ..CompleterRules::default() };
        assert_eq!(matching(&NAMES, "wall", contains), vec![1, 3, 4]);
        let folded = CompleterRules { case_sensitive: false, ..CompleterRules::default() };
        assert_eq!(matching(&NAMES, "WALL", folded), vec![0, 1, 3]);
        let both = CompleterRules { mode: MatchMode::Contains, case_sensitive: false, rows: 3 };
        assert_eq!(matching(&NAMES, "WALL", both), vec![0, 1, 3, 4]);
    }

    #[test]
    fn up_and_down_move_and_wrap() {
        assert_eq!(step(None, 1, 3), Some(0));
        assert_eq!(step(None, -1, 3), Some(2));
        assert_eq!(step(Some(0), 1, 3), Some(1));
        assert_eq!(step(Some(2), 1, 3), Some(0));
        assert_eq!(step(Some(0), -1, 3), Some(2));
        assert_eq!(step(Some(0), 1, 0), None);
    }

    #[test]
    fn the_list_scrolls_the_least_that_shows_the_row() {
        assert_eq!(reveal(0, 3, 20, 7), 0);
        assert_eq!(reveal(0, 7, 20, 7), 1);
        assert_eq!(reveal(5, 2, 20, 7), 2);
        // Wrapping to the last row shows the last page; to the first, the top.
        assert_eq!(reveal(0, 19, 20, 7), 13);
        assert_eq!(reveal(13, 0, 20, 7), 0);
        // A list that fits never scrolls.
        assert_eq!(reveal(0, 2, 3, 7), 0);
    }
}
