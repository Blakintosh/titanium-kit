//! `NotePicker`: a note's action picked from a grouped list that narrows as you type (Apex's notetracks table).

use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::{Enter, Escape, IndentInline, MoveDown, MoveUp};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px,
};

use crate::textbox::TextBox;
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::props::popup::{self, LINE};
use crate::theme::Theme;

/// The actions listed for a filter (`None`: the whole list), given the picker's actions: groups in order, each with
/// the indices of its actions; a `None` group name is listed without a heading.
pub type NoteGroups = Rc<dyn Fn(&[SharedString], Option<&str>) -> Vec<(Option<SharedString>, Vec<usize>)>>;

/// The user took an action from the list (or typed one exactly). Setting the value never emits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotePickerEvent {
    Pick(SharedString),
}

/// One line of the open list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Heading(SharedString),
    Action(usize),
}

struct List {
    lines: Vec<Line>,
    /// The highlighted line (always an action).
    highlight: Option<usize>,
    scroll: Scroll,
}

/// A note's action: the field shows it; typing opens the list narrowed to actions (or groups) containing every word
/// typed, the best match highlighted. ↑ ↓ walk the list, Enter or Tab take the highlight (Tab only after typing),
/// Esc puts the action back; ▾, Alt+↓ or F4 open the whole list on the current action with a few above it. A click
/// takes an action. Only a listed action is ever taken (typed text matching none is put back), and the keyboard stays
/// in the field: the list never takes focus.
///
/// # Use when
/// Apex's notetracks table (app-specific): a value from a long fixed list that reads better grouped.
/// # Don't use when
/// A short fixed list: use `ChoiceField`.
pub struct NotePicker {
    label: SharedString,
    actions: Vec<SharedString>,
    labels: Vec<SharedString>,
    current: SharedString,
    groups: NoteGroups,
    input: gpui_kit::Entity<TextInput>,
    list: Option<List>,
    typed: bool,
    syncing: bool,
    disabled: Option<SharedString>,
    bounds: Bounds<Pixels>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<NotePickerEvent> for NotePicker {}

impl Focusable for NotePicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

/// The list's most lines before it scrolls.
const MAX_LINES: usize = 13;

/// Where the list is scrolled to: its top line, with a fraction (a precision wheel moves it smoothly).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Scroll {
    top: f32,
}

impl Scroll {
    fn max_top(len: usize, lines: usize) -> f32 {
        len.saturating_sub(lines) as f32
    }

    fn wheel_in(&mut self, by: f32, len: usize, lines: usize) {
        self.top = (self.top - by).clamp(0., Self::max_top(len, lines));
    }

    /// Scrolls the least that shows line `index`.
    fn reveal_in(&mut self, index: usize, len: usize, lines: usize) {
        let i = index as f32;
        if i < self.top {
            self.top = i;
        } else if i + 1. > self.top + lines as f32 {
            self.top = i + 1. - lines as f32;
        }
        self.top = self.top.clamp(0., Self::max_top(len, lines));
    }

    /// The first line to draw and how far up to shift the lines.
    fn visible_in(&self, len: usize, _lines: usize) -> (usize, f32) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let first = (self.top.max(0.).floor() as usize).min(len);
        (first, (self.top - first as f32) * LINE)
    }
}

impl NotePicker {
    /// `actions` are the stored values and `labels` what each shows; `groups` lists them for a filter.
    pub fn new(
        label: impl Into<SharedString>,
        actions: Vec<SharedString>,
        labels: Vec<SharedString>,
        current: impl Into<SharedString>,
        groups: NoteGroups,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let current = current.into();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx);
            input.set_value(current.clone(), window, cx);
            input
        });
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Change if !this.syncing => {
                    this.typed = true;
                    let text = this.input.read(cx).value().to_string();
                    this.open(Some(&text), cx);
                }
                TextInputEvent::Focus if !this.typed => this.input.update(cx, |i, cx| i.select_all(window, cx)),
                TextInputEvent::Blur => this.commit_typed(window, cx),
                _ => {}
            }),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if !window.is_window_active() {
                    this.close(cx);
                }
            }),
        ];
        NotePicker {
            label: label.into(),
            actions,
            labels,
            current,
            groups,
            input,
            list: None,
            typed: false,
            syncing: false,
            disabled: None,
            bounds: Bounds::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The action now (from the app). Typing in progress is dropped.
    pub fn set_value(&mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let value = value.into();
        if value == self.current && !self.typed {
            return;
        }
        self.current = value;
        self.show_value(window, cx);
    }

    /// The actions offered (the deffile's for the asset now).
    pub fn set_actions(&mut self, actions: Vec<SharedString>, labels: Vec<SharedString>, cx: &mut Context<Self>) {
        if actions != self.actions || labels != self.labels {
            self.actions = actions;
            self.labels = labels;
            self.close(cx);
        }
    }

    pub fn set_disabled(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        self.disabled = reason;
        self.close(cx);
    }

    /// The actions listed now, in order, and the headings (for tests and the harness).
    pub fn listed(&self) -> (Vec<SharedString>, Vec<SharedString>) {
        let Some(list) = &self.list else { return (Vec::new(), Vec::new()) };
        let mut actions = Vec::new();
        let mut headings = Vec::new();
        for line in &list.lines {
            match line {
                Line::Heading(h) => headings.push(h.clone()),
                Line::Action(i) => actions.push(self.actions[*i].clone()),
            }
        }
        (actions, headings)
    }

    /// The highlighted action, if the list is open.
    pub fn highlighted(&self) -> Option<SharedString> {
        let list = self.list.as_ref()?;
        match list.lines.get(list.highlight?)? {
            Line::Action(i) => Some(self.actions[*i].clone()),
            Line::Heading(_) => None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.list.is_some()
    }

    fn show_value(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.current.clone();
        self.syncing = true;
        self.input.update(cx, |input, cx| input.set_value(value, window, cx));
        self.syncing = false;
        self.typed = false;
        self.close(cx);
    }

    /// Opens the list (every action with no filter, the current one highlighted), or narrows the open one.
    fn open(&mut self, filter: Option<&str>, cx: &mut Context<Self>) {
        if self.disabled.is_some() {
            return;
        }
        let filter = filter.map(str::trim).filter(|f| !f.is_empty());
        let mut lines = Vec::new();
        for (group, actions) in (self.groups)(&self.actions, filter) {
            if let Some(g) = group {
                lines.push(Line::Heading(g));
            }
            lines.extend(actions.into_iter().filter(|i| *i < self.actions.len()).map(Line::Action));
        }
        let find = |pred: &dyn Fn(&str) -> bool| {
            lines.iter().position(|l| matches!(l, Line::Action(i) if pred(&self.actions[*i])))
        };
        let highlight = match filter {
            None => find(&|a| a == self.current.as_ref()),
            Some(f) => {
                let f = f.to_lowercase();
                find(&|a| a.to_lowercase() == f).or_else(|| find(&|a| a.to_lowercase().starts_with(&f))).or_else(|| find(&|_| true))
            }
        };
        let mut scroll = Scroll::default();
        if let Some(h) = highlight {
            // The whole list opens on the current action with a few above it, its top on a whole line.
            if filter.is_none() {
                scroll.top = (h.saturating_sub(3) as f32).min(lines.len().saturating_sub(MAX_LINES) as f32).max(0.);
            } else {
                scroll.reveal_in(h, lines.len(), MAX_LINES);
            }
        }
        self.list = Some(List { lines, highlight, scroll });
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.list.take().is_some() {
            cx.notify();
        }
    }

    fn pick(&mut self, action: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let changed = action != self.current;
        self.current = action.clone();
        self.show_value(window, cx);
        if changed {
            cx.emit(NotePickerEvent::Pick(action));
        }
    }

    /// The field's text, if it names an action exactly (any case), becomes the action; anything else is put back.
    fn commit_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
        let text = self.input.read(cx).value().trim().to_lowercase();
        match self.actions.iter().find(|a| a.to_lowercase() == text).cloned() {
            Some(a) if a != self.current => self.pick(a, window, cx),
            _ => {
                if self.typed || self.input.read(cx).value() != self.current {
                    self.show_value(window, cx);
                }
            }
        }
    }

    fn move_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(list) = self.list.as_mut() else { return };
        let actions: Vec<usize> = list.lines.iter().enumerate().filter(|(_, l)| matches!(l, Line::Action(_))).map(|(i, _)| i).collect();
        if actions.is_empty() {
            return;
        }
        let at = list.highlight.and_then(|h| actions.iter().position(|&a| a == h));
        let next = match at {
            None if down => 0,
            None => actions.len() - 1,
            Some(k) if down => (k + 1).min(actions.len() - 1),
            Some(k) => k.saturating_sub(1),
        };
        list.highlight = Some(actions[next]);
        // A heading just above the first action of its group comes into view with it.
        let line = actions[next];
        let reveal = if line > 0 && matches!(list.lines[line - 1], Line::Heading(_)) && !down { line - 1 } else { line };
        list.scroll.reveal_in(reveal, list.lines.len(), MAX_LINES);
        if down {
            list.scroll.reveal_in(line, list.lines.len(), MAX_LINES);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = &k.modifiers;
        match (k.key.as_str(), m.alt, m.control || m.shift || m.platform) {
            ("down", true, false) | ("f4", false, false) => {
                if self.list.is_some() {
                    self.close(cx);
                } else {
                    self.open(None, cx);
                }
            }
            _ => return,
        }
        let _ = window;
        cx.stop_propagation();
    }

    fn render_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette;
        let width = self.bounds.size.width.max(px(240.));
        let card = popup::card(cx)
            .id("note-actions")
            .role(Role::ListBox)
            .aria_label("Actions")
            .w(width)
            .text_size(px(crate::tokens::Text::Caption.size_px()))
            .text_color(p.fg.hsla())
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if !this.bounds.contains(&event.position) {
                    this.close(cx);
                }
            }));
        let Some(list) = self.list.as_ref() else { return card.into_any_element() };
        if list.lines.is_empty() {
            return card
                .child(div().h(px(LINE)).px(px(10.)).flex().items_center().text_color(p.muted.hsla()).child("No action matches"))
                .into_any_element();
        }
        let len = list.lines.len();
        let (first, offset) = list.scroll.visible_in(len, MAX_LINES);
        let rows = (first..(first + MAX_LINES + 1).min(len))
            .map(|i| match &list.lines[i] {
                Line::Heading(g) => div()
                    .id(("note-group", i))
                    .h(px(LINE))
                    .flex_none()
                    .flex()
                    .items_end()
                    .pb(px(3.))
                    .px(px(12.))
                    .text_size(px(crate::tokens::Text::Micro.size_px()))
                    .text_color(p.subtle.hsla())
                    .child(g.clone())
                    .into_any_element(),
                Line::Action(a) => {
                    let a = *a;
                    let highlighted = list.highlight == Some(i);
                    let current = self.actions[a] == self.current;
                    let mut row = div()
                        .id(("note-action", i))
                        .role(Role::ListBoxOption)
                        .aria_label(self.labels[a].clone())
                        .aria_selected(highlighted)
                        .h(px(LINE))
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .mx(px(4.))
                        .rounded(crate::tokens::Radius::Xs.px())
                        .cursor_pointer()
                        .child(div().truncate().child(self.labels[a].clone()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                                let action = this.actions[a].clone();
                                this.pick(action, window, cx);
                            }),
                        );
                    if current {
                        row = row.font_weight(gpui_kit::FontWeight::SEMIBOLD);
                    }
                    row = if highlighted { row.bg(p.accent.with_alpha(0.18).hsla()) } else { row.hover(move |s| s.bg(p.hover.hsla())) };
                    row.into_any_element()
                }
            })
            .collect::<Vec<_>>();
        let shown = len.min(MAX_LINES) as f32;
        card.on_scroll(cx.listener(move |this, event, _, cx| {
            if let Some(list) = this.list.as_mut() {
                list.scroll.wheel_in(popup::wheel_lines(event), len, MAX_LINES);
            }
            cx.stop_propagation();
            cx.notify();
        }))
        .child(div().h(px(shown * LINE)).overflow_hidden().child(div().relative().top(px(-offset)).flex().flex_col().children(rows)))
        .into_any_element()
    }
}

impl Render for NotePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let enabled = self.disabled.is_none();
        let entity = cx.entity();
        let arrow = div()
            .id("note-actions-all")
            .role(Role::Button)
            .aria_label("Show actions")
            .flex_none()
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::tokens::Radius::Xs.px())
            .cursor_pointer()
            .text_color(p.muted.hsla())
            .hover(move |s| s.bg(p.hover.hsla()).text_color(p.fg.hsla()))
            .tooltip(crate::props::tip("Actions (Alt+↓)"))
            .child(Icon::ChevronDown.xsmall())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if this.list.is_some() {
                        this.close(cx);
                    } else {
                        let focus = this.input.read(cx).focus_handle(cx);
                        if !focus.is_focused(window) {
                            focus.focus(window, cx);
                        }
                        this.open(None, cx);
                    }
                }),
            );
        let mut input = TextBox::new(&self.input).aria_label(self.label.clone()).disabled(!enabled);
        if enabled {
            input = input.suffix(arrow);
        }
        let input = gpui_kit::Styled::h(input, crate::props::field_height());
        let mut wrap = div()
            .id("note-picker")
            .relative()
            .w_full()
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.list.is_some() {
                    this.move_highlight(true, cx);
                } else {
                    let text = this.input.read(cx).value().to_string();
                    let filter = this.typed.then_some(text);
                    this.open(filter.as_deref(), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.list.is_some() {
                    this.move_highlight(false, cx);
                } else {
                    let text = this.input.read(cx).value().to_string();
                    let filter = this.typed.then_some(text);
                    this.open(filter.as_deref(), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Enter, window, cx| {
                match this.highlighted() {
                    Some(a) => this.pick(a, window, cx),
                    None => this.commit_typed(window, cx),
                }
                this.input.update(cx, |i, cx| i.select_all(window, cx));
            }))
            .on_action(cx.listener(|this, _: &IndentInline, window, cx| {
                // Tab takes the highlight only when typing narrowed the list; the keyboard moves on either way.
                match this.highlighted().filter(|_| this.typed) {
                    Some(a) => this.pick(a, window, cx),
                    None => this.commit_typed(window, cx),
                }
                cx.propagate();
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.list.is_some() || this.input.read(cx).value() != this.current {
                    this.show_value(window, cx);
                    this.input.update(cx, |i, cx| i.select_all(window, cx));
                } else {
                    cx.propagate();
                }
            }))
            .on_prepaint(move |bounds, _, cx| entity.update(cx, |this, _| this.bounds = bounds))
            .child(input);
        if let Some(reason) = self.disabled.clone() {
            wrap = wrap.tooltip(crate::props::tip(reason));
        }
        if self.list.is_some() {
            wrap = wrap.child(popup::below(self.render_list(cx)));
        }
        wrap
    }
}
