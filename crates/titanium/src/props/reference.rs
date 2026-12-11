//! `RefField`: a reference to another asset, typed with suggestions from the app's index.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::{Enter, Escape, IndentInline, MoveDown, MovePageDown, MovePageUp, MoveUp};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, Subscription, Task, TestSupportExt as _,
    UnderlineStyle, Window, div, px,
};

use super::popup::{self, LINE, LINES, ListScroll};
use crate::textbox::TextBox;
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::{Kind, Theme};
use crate::tokens::Text;

/// One suggestion: the asset's name, and a second column (the GDT it lives in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefSuggestion {
    pub name: SharedString,
    pub detail: SharedString,
}

impl RefSuggestion {
    pub fn new(name: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        RefSuggestion { name: name.into(), detail: detail.into() }
    }
}

/// What the field asks its source for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefQuery {
    /// Assets matching what was typed, best first (at most 50).
    Typed(SharedString),
    /// Every asset of the type, in name order (Alt+↓, F4, ▾).
    All,
}

/// The app's index, asked for suggestions. Answer at once with `Task::ready(…)`, or later from a background task: a
/// newer question cancels an older one, and "Loading…" shows if the answer takes more than 150 ms. An empty answer
/// says so ("No xmodel named ‘x’"), unless the type has no assets at all, which closes it.
pub type RefSource = Rc<dyn Fn(RefQuery, &mut Window, &mut App) -> Task<Vec<RefSuggestion>>>;

/// What a [`RefField`] asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefEvent {
    /// The user committed a name: Enter, Tab or a click on a suggestion, or leaving the field after typing.
    Commit(SharedString),
    /// Go to the named asset: F12, the → button, or Ctrl+click on the name.
    Follow(SharedString),
}

struct Suggestions {
    items: Vec<RefSuggestion>,
    highlight: Option<usize>,
    scroll: ListScroll,
    /// What was typed when the list was asked for, for marking the match.
    query: SharedString,
    all: bool,
    /// Plain copy in place of results ("No xmodel named ‘x’").
    message: Option<SharedString>,
}

/// Where the highlight goes when it moves by `by` lines (an arrow is 1, a page 9 or 10): it stays within the list,
/// and going above the first line clears it, so Enter commits what was typed.
fn moved(highlight: Option<usize>, by: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let to = highlight.map_or(-1, |h| h as isize) + by;
    usize::try_from(to).ok().map(|t| t.min(len - 1))
}

/// The line the whole list opens on (Alt+↓, F4, ▾): the current name, or where it would sort among the names (`key`
/// lower-cased; the names are in order).
fn centre_index(items: &[RefSuggestion], key: &str) -> usize {
    items
        .iter()
        .position(|i| i.name.to_lowercase() == key)
        .unwrap_or_else(|| items.iter().position(|i| i.name.to_lowercase().as_str() > key).unwrap_or(items.len()))
}

/// What an empty list says: no assets of the type at all (every asset was asked for), or none that match what was typed.
fn empty_message(type_name: &str, all: bool, typed: &str) -> String {
    if all { format!("No {type_name} in the loaded GDTs") } else { format!("No {type_name} named ‘{typed}’") }
}

/// A reference to another asset: a text field with the kind's dot, ▾ to list every asset of the type and → to open
/// the one named. Typing lists matches from the app's [`RefSource`].
///
/// Keys: typing opens matches; Alt+↓ or F4 lists every asset (centred on the current name); with the list open ↓/↑
/// move the highlight (↑ above the first clears it), Page Up/Down move 9 lines, Enter accepts the highlight or
/// commits what was typed, Tab accepts the highlight (or the exact name typed) and otherwise moves on, Esc closes the
/// list and a second Esc puts back the committed name. F12 or Ctrl+click follows the reference. The list closes on a
/// click outside, when the window loses focus, when the field moves, or when the field loses the keyboard.
///
/// # Use when
/// A property that names another asset (a model, a material, a weapon).
/// # Don't use when
/// The value is one of a fixed set: use `ChoiceField`. A file on disk: use `PathField`.
/// # Example
/// ```ignore
/// let source: RefSource = Rc::new(|query, _, cx| Task::ready(index.read(cx).suggest("xmodel", &query)));
/// let model = cx.new(|cx| RefField::new("World model", Kind::A, "xmodel", "p7_banner", source, window, cx));
/// ```
pub struct RefField {
    label: SharedString,
    kind: Option<Kind>,
    type_name: SharedString,
    value: SharedString,
    input: gpui_kit::Entity<TextInput>,
    source: RefSource,
    can_follow: bool,
    disabled: Option<SharedString>,
    inherited: bool,
    /// What is wrong with the name, shown as a ⚠ beside ▾ (a line list's missing material).
    problem: Option<SharedString>,
    /// A shorter field than a form row's (a line list's items).
    height: Option<Pixels>,
    /// Enter that closes no list also reaches the field's parent (a line list moves on to its next item).
    enter_through: bool,
    list: Option<Suggestions>,
    /// Bumped by every question, so only the newest answer lands.
    asked: u64,
    waiting: bool,
    loading: bool,
    fetch: Option<Task<()>>,
    loading_timer: Option<Task<()>>,
    bounds: Bounds<Pixels>,
    /// Drawn boxed at rest instead of the quiet property-row look (`set_boxed`).
    boxed: bool,
    /// The pointer is over the field: its buttons show, as they do while the pointer is anywhere on its row.
    hovered: bool,
    opened_at: Option<gpui_kit::Point<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RefEvent> for RefField {}

impl Focusable for RefField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl RefField {
    /// `label` is the accessible name; `type_name` is the asset type as users know it ("xmodel"), used in the
    /// buttons' tooltips.
    pub fn new(
        label: impl Into<SharedString>,
        kind: impl Into<Option<Kind>>,
        type_name: impl Into<SharedString>,
        value: impl Into<SharedString>,
        source: RefSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_placeholder(label, kind, type_name, value, "", source, window, cx)
    }

    /// As [`RefField::new`], with `placeholder` in the empty field ("Add a material").
    #[allow(clippy::too_many_arguments, reason = "the constructor's own arguments and one more")]
    pub fn with_placeholder(
        label: impl Into<SharedString>,
        kind: impl Into<Option<Kind>>,
        type_name: impl Into<SharedString>,
        value: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        source: RefSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let value = value.into();
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder(placeholder);
            input.set_value(value.clone(), window, cx);
            input
        });
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Change => {
                    let text = this.input.read(cx).value();
                    // Text arriving while the box has no keyboard focus came from assistive technology (SetValue): it
                    // is entered as typed (AP-PROP-10).
                    if !this.input.read(cx).focus_handle(cx).is_focused(window) {
                        this.close(cx);
                        this.commit_typed(cx);
                        return;
                    }
                    if text.is_empty() {
                        this.close(cx);
                    } else {
                        this.ask(RefQuery::Typed(text), window, cx);
                    }
                }
                TextInputEvent::Blur => {
                    this.close(cx);
                    this.commit_typed(cx);
                }
                _ => {}
            }),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if !window.is_window_active() {
                    this.close(cx);
                }
            }),
        ];
        RefField {
            label: label.into(),
            kind: kind.into(),
            type_name: type_name.into(),
            value,
            input,
            source,
            can_follow: false,
            disabled: None,
            inherited: false,
            problem: None,
            height: None,
            boxed: false,
            hovered: false,
            enter_through: false,
            list: None,
            asked: 0,
            waiting: false,
            loading: false,
            fetch: None,
            loading_timer: None,
            bounds: Bounds::default(),
            opened_at: None,
            _subscriptions: subscriptions,
        }
    }

    /// The value comes from the asset's parent chain, not the asset: it's drawn quietly (subtle text) so the asset's
    /// own values stand out.
    /// Draws the field boxed at rest: the full well, its hairline and its follow arrow always showing. Off (the default)
    /// it is quiet in a property row, the value on a whisper of a recess, and the well, its edge and its follow arrow come
    /// up while the pointer is on the row or the field, or the field has focus. Turn it on for a field that sits
    /// outside a `PropertyRow`.
    pub fn set_boxed(&mut self, boxed: bool, cx: &mut Context<Self>) {
        if self.boxed != boxed {
            self.boxed = boxed;
            cx.notify();
        }
    }

    pub fn set_inherited(&mut self, inherited: bool, cx: &mut Context<Self>) {
        if self.inherited != inherited {
            self.inherited = inherited;
            cx.notify();
        }
    }

    /// The accessible name.
    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let label = label.into();
        if self.label != label {
            self.label = label;
            cx.notify();
        }
    }

    /// A ⚠ beside ▾ with `problem` as its tooltip; `None` clears it.
    pub fn set_problem(&mut self, problem: Option<SharedString>, cx: &mut Context<Self>) {
        if self.problem != problem {
            self.problem = problem;
            cx.notify();
        }
    }

    /// The field's height (a form row's by default).
    pub fn set_height(&mut self, height: Pixels, cx: &mut Context<Self>) {
        self.height = Some(height);
        cx.notify();
    }

    /// With this on, an Enter that had no list to close or pick from also goes to the field's parent, after the
    /// field committed what was typed.
    pub fn set_enter_through(&mut self, through: bool) {
        self.enter_through = through;
    }

    /// What the field shows now, typed or committed.
    pub fn text(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    /// Takes the keyboard with the whole name selected.
    pub fn focus_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        self.input.update(cx, |input, cx| input.select_all(window, cx));
    }

    /// Whether the suggestion list (or its "Loading…") is open.
    pub fn is_list_open(&self) -> bool {
        self.is_open()
    }

    /// The committed name. Typing in progress is dropped.
    pub fn set_value(&mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let value = value.into();
        if value == self.value && self.input.read(cx).value() == value {
            return;
        }
        self.value = value.clone();
        self.input.update(cx, |input, cx| input.set_value(value, window, cx));
        self.close(cx);
    }

    pub fn value(&self) -> &SharedString {
        &self.value
    }

    /// Whether the name resolves to an asset that can be opened (→ shows, F12 and Ctrl+click work).
    pub fn set_can_follow(&mut self, can_follow: bool, cx: &mut Context<Self>) {
        self.can_follow = can_follow;
        cx.notify();
    }

    pub fn set_disabled(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        self.disabled = reason;
        self.close(cx);
    }

    /// Takes the keyboard with the whole name selected and every asset of the type listed (a slot's Replace ▾ →
    /// Choose material…).
    pub fn begin_choosing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        self.input.update(cx, |input, cx| input.select_all(window, cx));
        if !self.list.as_ref().is_some_and(|l| l.all) {
            self.ask(RefQuery::All, window, cx);
        }
    }

    /// What is typed, when it differs from the value (a commit that has not happened yet).
    pub fn typed_text(&self, cx: &App) -> Option<String> {
        let text = self.input.read(cx).value();
        (text != self.value).then(|| text.to_string())
    }

    /// Ctrl+Z with typing pending throws the typing away. Returns whether there was any.
    pub fn discard_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.input.read(cx).value() == self.value {
            return false;
        }
        let value = self.value.clone();
        self.input.update(cx, |input, cx| input.set_value(value, window, cx));
        self.close(cx);
        true
    }

    fn ask(&mut self, query: RefQuery, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled.is_some() {
            return;
        }
        self.asked += 1;
        let asked = self.asked;
        self.waiting = true;
        let answer = (self.source)(query.clone(), window, cx);
        self.fetch = Some(cx.spawn_in(window, async move |this, cx| {
            let items = answer.await;
            // Typing that matches nothing, in a type with no assets at all, has nothing to say: the list stays shut.
            let mut type_empty = false;
            if items.is_empty()
                && matches!(query, RefQuery::Typed(_))
                && let Ok(all) = this.update_in(cx, |this, window, cx| (this.source)(RefQuery::All, window, cx))
            {
                type_empty = all.await.is_empty();
            }
            this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.show(query, items, type_empty, cx);
                }
            })
            .ok();
        }));
        self.loading_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            this.update(cx, |this, cx| {
                if this.asked == asked && this.waiting {
                    this.loading = true;
                    this.opened_at = Some(this.bounds.origin);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn show(&mut self, query: RefQuery, items: Vec<RefSuggestion>, type_empty: bool, cx: &mut Context<Self>) {
        self.waiting = false;
        self.loading = false;
        self.loading_timer = None;
        let (all, typed) = match &query {
            RefQuery::All => (true, self.value.clone()),
            RefQuery::Typed(text) => (false, text.clone()),
        };
        if items.is_empty() {
            if type_empty {
                self.close(cx);
                return;
            }
            let message = empty_message(&self.type_name, all, &typed);
            self.list = Some(Suggestions {
                items,
                highlight: None,
                scroll: ListScroll::default(),
                query: SharedString::default(),
                all,
                message: Some(message.into()),
            });
            self.opened_at = Some(self.bounds.origin);
            cx.notify();
            return;
        }
        let key = typed.to_lowercase();
        // Only an exact name is highlighted for you: Enter must never trade what was typed for a guess.
        let highlight = items.iter().position(|i| i.name.to_lowercase() == key);
        let mut scroll = ListScroll::default();
        if all {
            // The whole list opens on the current name, or where it would sort.
            scroll.centre(centre_index(&items, &key), items.len());
        } else if let Some(h) = highlight {
            scroll.reveal(h, items.len());
        }
        self.list = Some(Suggestions { items, highlight, scroll, query: if all { SharedString::default() } else { typed }, all, message: None });
        self.opened_at = Some(self.bounds.origin);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        self.waiting = false;
        self.fetch = None;
        self.loading_timer = None;
        if self.list.take().is_some() || self.loading {
            self.loading = false;
            cx.notify();
        }
        self.opened_at = None;
    }

    fn is_open(&self) -> bool {
        self.list.is_some() || self.loading
    }

    fn toggle_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.as_ref().is_some_and(|l| l.all) {
            self.close(cx);
        } else {
            self.ask(RefQuery::All, window, cx);
        }
    }

    fn commit_typed(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        if text != self.value {
            self.value = text.clone();
            cx.emit(RefEvent::Commit(text));
        }
    }

    fn accept(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.list.as_ref().and_then(|l| l.items.get(index)).map(|i| i.name.clone()) else { return };
        self.close(cx);
        self.input.update(cx, |input, cx| {
            input.set_value(name.clone(), window, cx);
            input.select_all(window, cx);
        });
        if name != self.value {
            self.value = name.clone();
            cx.emit(RefEvent::Commit(name));
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        if self.can_follow && !self.value.is_empty() {
            cx.emit(RefEvent::Follow(self.value.clone()));
        }
    }

    fn move_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(list) = self.list.as_mut() else { return };
        let len = list.items.len();
        // ↑ (or a page up) past the first line clears the highlight: Enter then commits what was typed.
        list.highlight = moved(list.highlight, by, len);
        if let Some(h) = list.highlight {
            list.scroll.reveal(h, len);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = &k.modifiers;
        match (k.key.as_str(), m.alt, m.control || m.shift || m.platform) {
            // With any list open (typed or whole) these close it; with none, they list every asset.
            ("down", true, false) | ("f4", false, false) => {
                if self.is_open() { self.close(cx) } else { self.ask(RefQuery::All, window, cx) }
            }
            ("up", true, false) => self.close(cx),
            ("f12", false, false) => self.follow(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette;
        let (_, _, _, mono) = Text::Mono.metrics();
        let width = self.bounds.size.width.clamp(px(360.), px(560.));
        let mut card = popup::card(cx)
            .id("suggestions")
            .role(Role::ListBox)
            .aria_label("Suggestions")
            .test_support()
            .w(width)
            .text_size(px(crate::tokens::Text::Mono.size_px()))
            .text_color(p.fg.hsla())
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // The field's own buttons toggle the list themselves.
                if !this.bounds.contains(&event.position) {
                    this.close(cx);
                }
            }));
        let Some(list) = self.list.as_ref() else {
            return card
                .child(div().h(px(LINE)).px(px(12.)).flex().items_center().text_color(p.subtle.hsla()).child("Loading…"))
                .into_any_element();
        };
        if let Some(message) = &list.message {
            return card
                .child(
                    div()
                        .id("message")
                        .role(Role::Label)
                        .aria_label(message.clone())
                        .test_support()
                        .h(px(LINE))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .text_color(p.subtle.hsla())
                        .child(message.clone()),
                )
                .into_any_element();
        }
        let len = list.items.len();
        let (range, offset) = list.scroll.visible(len);
        let query = list.query.to_lowercase();
        let rows = range
            .map(|i| {
                let item = &list.items[i];
                let highlighted = list.highlight == Some(i);
                let name = StyledText::new(item.name.clone()).with_highlights(match_range(&item.name, &query).map(|r| {
                    (
                        r,
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            underline: Some(UnderlineStyle { thickness: px(1.), ..Default::default() }),
                            ..Default::default()
                        },
                    )
                }));
                let mut row = div()
                    .id(("suggestion", i))
                    .role(Role::ListBoxOption)
                    .aria_label(item.name.clone())
                    .aria_selected(highlighted)
                    .test_support()
                    .h(px(LINE))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(8.))
                    .mx(px(4.))
                    .rounded(crate::tokens::Radius::Xs.px())
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().font_family(mono.family()).child(name))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(150.))
                            .truncate()
                            .text_color(p.subtle.hsla())
                            .text_size(px(crate::tokens::Text::Caption.size_px()))
                            .child(item.detail.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.accept(i, window, cx);
                        }),
                    );
                row = if highlighted { row.bg(p.accent.with_alpha(0.18).hsla()) } else { row.hover(move |s| s.bg(p.hover.hsla())) };
                row.into_any_element()
            })
            .collect();
        card = card.on_scroll(cx.listener(move |this, event, _, cx| {
            if let Some(list) = this.list.as_mut() {
                list.scroll.wheel(popup::wheel_lines(event), len);
            }
            cx.stop_propagation();
            cx.notify();
        }));
        card.child(popup::window(rows, offset, len)).into_any_element()
    }
}

/// Where `query` (already lower-case) sits in `name`, ignoring case.
fn match_range(name: &str, query: &str) -> Option<std::ops::Range<usize>> {
    if query.is_empty() {
        return None;
    }
    let lower = name.to_lowercase();
    // Lower-casing can change byte lengths outside ASCII; then there is no safe range to mark.
    if lower.len() != name.len() {
        return None;
    }
    let start = lower.find(query)?;
    let end = start + query.len();
    (name.is_char_boundary(start) && name.is_char_boundary(end)).then_some(start..end)
}

impl RefField {
    /// The field's keys while it has the keyboard: the list's, then F12 and Ctrl+click to follow.
    fn keys(el: gpui_kit::Stateful<gpui_kit::Div>, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        el
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.list.is_some() { this.move_highlight(1, cx) } else { cx.propagate() }
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.list.is_some() { this.move_highlight(-1, cx) } else { cx.propagate() }
            }))
            .on_action(cx.listener(|this, _: &MovePageDown, _, cx| match this.list.as_ref().map(|l| l.highlight.is_none()) {
                Some(none) => this.move_highlight(if none { LINES as isize } else { LINES as isize - 1 }, cx),
                None => cx.propagate(),
            }))
            .on_action(cx.listener(|this, _: &MovePageUp, _, cx| {
                if this.list.is_some() { this.move_highlight(-(LINES as isize - 1), cx) } else { cx.propagate() }
            }))
            .on_action(cx.listener(|this, _: &Enter, window, cx| {
                let was_open = this.is_open();
                match this.list.as_ref().and_then(|l| l.highlight) {
                    Some(h) => this.accept(h, window, cx),
                    None => {
                        this.close(cx);
                        this.commit_typed(cx);
                        this.input.update(cx, |input, cx| input.select_all(window, cx));
                        if this.enter_through && !was_open {
                            cx.propagate();
                        }
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &IndentInline, window, cx| {
                // Tab takes the highlight, or the exact name typed, and never trades the typing for a guess.
                let text = this.input.read(cx).value().to_lowercase();
                let pick = this.list.as_ref().and_then(|l| {
                    l.highlight.or_else(|| l.items.first().filter(|i| i.name.to_lowercase() == text).map(|_| 0))
                });
                match pick {
                    Some(i) => this.accept(i, window, cx),
                    None => {
                        this.close(cx);
                        cx.propagate();
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.is_open() {
                    this.close(cx);
                } else if !this.discard_typing(window, cx) {
                    cx.propagate();
                }
            }))
            // Ctrl+click on the name follows it, as in a code editor.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left && event.modifiers.control && this.can_follow {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.follow(cx);
                }
            }))
    }
}

impl Render for RefField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let entity = cx.entity();
        let wide = f32::from(self.bounds.size.width) >= super::BUTTONS_MIN_WIDTH || self.bounds.size.width == px(0.);
        let enabled = self.disabled.is_none();
        let shown = self.boxed || self.hovered || self.is_open() || self.input.read(cx).focus_handle(cx).is_focused(window);
        // `face`: the icon shows now; otherwise it comes up with the row (the button itself is always there).
        let button = |id: &'static str, icon: Icon, label: SharedString, face: bool| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .test_support()
                .flex_none()
                .size(crate::tokens::ControlSize::Compact.height())
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::tokens::Radius::Xs.px())
                .cursor_pointer()
                .text_color(p.muted.hsla())
                .hover(move |s| s.bg(p.hover.hsla()).text_color(p.fg.hsla()))
                .tooltip(super::tip(label))
                // These answer a mouse press; the empty click handler lets UI Automation Invoke them.
                .on_click(|_, _, _| {})
                .child(crate::textbox::reveal(icon.xsmall(), face))
        };
        let warning = self.problem.clone().map(|problem| {
            div()
                .id("problem")
                .role(Role::Image)
                .aria_label(problem.clone())
                .test_support()
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.danger.hsla())
                .tooltip(super::tip(problem))
                .child(Icon::Warning.xsmall())
        });
        let buttons = (wide && enabled).then(|| {
            // The chevron stays, quietly, so the field reads as one that lists; the follow arrow comes up with the row.
            let all = button("all", Icon::ChevronDown, format!("All {} assets (Alt+↓)", self.type_name).into(), true)
                .when(!shown, |d| d.text_color(p.subtle.hsla()).group_hover(super::ROW_GROUP, move |s| s.text_color(p.muted.hsla())))
                .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    let focus = this.input.read(cx).focus_handle(cx);
                    if !focus.is_focused(window) {
                        focus.focus(window, cx);
                    }
                    this.toggle_all(window, cx);
                }),
            );
            let open = (self.can_follow && !self.value.is_empty()).then(|| {
                button("open", Icon::ArrowRight, format!("Open {} (F12, or Ctrl+click the name)", self.value).into(), shown).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.follow(cx);
                    }),
                )
            });
            div().flex().items_center().gap(px(2.)).children(open).child(all)
        });
        let buttons = match (warning, buttons) {
            (None, None) => None,
            (warning, buttons) => Some(div().flex().items_center().gap(px(2.)).children(warning).children(buttons)),
        };
        // Only show the kind dot once the field holds a name: an empty box shouldn't carry a stray coloured square.
        let filled = !self.input.read(cx).value().trim().is_empty();
        let mut input = TextBox::new(&self.input).aria_label(self.label.clone()).disabled(!enabled).ghost(!self.boxed);
        if filled {
            let dot = div().size(px(6.)).bg(self.kind.map_or(p.border_strong, |k| p.kind(k)).hsla());
            input = input.prefix(dot);
        }
        if let Some(buttons) = buttons {
            input = input.suffix(buttons);
        }
        input = super::mono_input(input, self.height.unwrap_or_else(super::field_height));
        if self.inherited {
            use gpui_kit::Styled as _;
            input = input.text_color(p.subtle.hsla());
        }
        let mut wrap = Self::keys(div().id("reference"), cx)
            .relative()
            .w_full()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.hovered != *hovered {
                    this.hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_prepaint(move |bounds, window, cx| {
                entity.update(cx, |this, cx| {
                    this.bounds = bounds;
                    // The form scrolled under the open list: it would hang detached from the field, so it closes.
                    if let Some(at) = this.opened_at
                        && ((at.x - bounds.origin.x).abs() > px(0.5) || (at.y - bounds.origin.y).abs() > px(0.5))
                    {
                        let entity = cx.entity();
                        window.defer(cx, move |_, cx| entity.update(cx, |this, cx| this.close(cx)));
                    }
                })
            })
            .child(input);
        if let Some(reason) = self.disabled.clone() {
            wrap = wrap.tooltip(super::tip(reason));
        }
        if self.is_open() {
            wrap = wrap.child(popup::below(self.render_list(cx)));
        }
        wrap
    }
}

#[cfg(test)]
mod tests {
    use super::{RefSuggestion, centre_index, empty_message, match_range, moved};

    fn names(n: &[&str]) -> Vec<RefSuggestion> {
        n.iter().map(|n| RefSuggestion::new(*n, "gdt")).collect()
    }

    #[test]
    fn ap_prop_64_the_whole_list_opens_on_the_current_name_or_where_it_would_sort() {
        let items = names(&["alpha", "bravo", "delta", "echo"]);
        assert_eq!(centre_index(&items, "delta"), 2, "the current name");
        assert_eq!(centre_index(&items, "charlie"), 2, "where it would sort");
        assert_eq!(centre_index(&items, ""), 0, "an empty value opens at the top");
        assert_eq!(centre_index(&items, "zulu"), 4, "past the end");
    }

    #[test]
    fn ap_prop_65_arrows_and_pages_move_the_highlight_and_going_above_the_first_clears_it() {
        assert_eq!(moved(None, 1, 30), Some(0), "down from nothing lands on the first");
        assert_eq!(moved(None, 10, 30), Some(9), "a page from nothing moves 10");
        assert_eq!(moved(Some(2), 9, 30), Some(11));
        assert_eq!(moved(Some(2), 9, 5), Some(4), "stops at the last line");
        assert_eq!(moved(Some(0), -1, 30), None, "up above the first clears");
        assert_eq!(moved(Some(3), -9, 30), None, "a page up past the first clears too");
        assert_eq!(moved(None, -1, 30), None);
        assert_eq!(moved(Some(0), 1, 0), None, "an empty list has no highlight");
    }

    #[test]
    fn ap_prop_67_an_empty_list_says_why() {
        assert_eq!(empty_message("xmodel", true, "p7"), "No xmodel in the loaded GDTs");
        assert_eq!(empty_message("xmodel", false, "p7_x"), "No xmodel named ‘p7_x’");
    }

    #[test]
    fn the_match_is_found_ignoring_case() {
        assert_eq!(match_range("P7_Zm_Banner", "banner"), Some(6..12));
        assert_eq!(match_range("p7_banner", "x"), None);
        assert_eq!(match_range("p7_banner", ""), None);
    }
}
