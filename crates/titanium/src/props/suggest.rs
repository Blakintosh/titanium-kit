//! `SuggestField`: a text field that offers the values something else knows (the files in a folder, a model's bones).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::{Enter, Escape, MoveDown, MoveUp};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _, Window, div, px,
};

use super::popup::{self, LINE, ListScroll};
use crate::textbox::TextBox;
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::Theme;

/// What a source offers: the values, and what to say when there are none ("No files in model_export").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggested {
    pub items: Vec<SharedString>,
    pub empty: SharedString,
}

/// Where the values come from. Answer at once with `Task::ready(…)` or from a background task; the field asks when
/// the pointer or keyboard comes to it, and again only after [`SuggestField::set_source`] or
/// [`SuggestField::invalidate`].
pub type SuggestSource = Rc<dyn Fn(&mut Window, &mut App) -> Task<Suggested>>;

/// What a [`SuggestField`] asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestEvent {
    /// The user committed a value: Enter, a click on a suggestion, or leaving the field after typing.
    Commit(SharedString),
}

enum Load {
    Unloaded,
    Loading,
    Ready(Suggested),
}

struct Open {
    /// The values shown: all of them, or the ones containing what was typed.
    items: Vec<SharedString>,
    highlight: Option<usize>,
    scroll: ListScroll,
}

/// A text field with a list of values to pick from, loaded in the background the first time it's needed.
///
/// Keys: typing narrows the list to the values containing it; with the list open ↑/↓ move the highlight and write it
/// into the field without committing; Enter commits and closes; Esc closes, and a second Esc puts back the committed
/// value; Alt+↓ or F4 opens or closes the list. A click on a value commits it. The ▾ needs a source and an install,
/// hides once the source is known to offer nothing, and hides below 110 px. "Loading…" shows after 150 ms; the
/// newest load wins.
///
/// # Use when
/// A property whose values are things on disk or in a model: a file in a folder, a bone.
/// # Don't use when
/// The values are other assets: use `RefField`. The set is fixed and small: use `ChoiceField`.
pub struct SuggestField {
    label: SharedString,
    value: SharedString,
    input: Entity<TextInput>,
    source: Option<SuggestSource>,
    /// The install the source reads from is there.
    available: bool,
    load: Load,
    /// Bumped by every load, so only the newest answer lands.
    asked: u64,
    fetch: Option<Task<()>>,
    loading_timer: Option<Task<()>>,
    /// The list was asked for while it was still loading.
    wants_open: bool,
    show_loading: bool,
    list: Option<Open>,
    /// A ↑/↓ is writing a suggestion into the field: not typing.
    writing: bool,
    disabled: Option<SharedString>,
    inherited: bool,
    /// A shorter field than a form row's (a line list's items).
    height: Option<Pixels>,
    /// Enter that closes no list also reaches the field's parent.
    enter_through: bool,
    bounds: Bounds<Pixels>,
    /// Drawn boxed at rest instead of the quiet property-row look (`set_boxed`).
    boxed: bool,
    /// The pointer is over the field: its buttons show, as they do while the pointer is anywhere on its row.
    hovered: bool,
    opened_at: Option<gpui_kit::Point<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SuggestEvent> for SuggestField {}

impl Focusable for SuggestField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

const BUTTON_MIN_WIDTH: f32 = 110.;

impl SuggestField {
    pub fn new(
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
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
        let focus = input.read(cx).focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Change if !this.writing && this.input.read(cx).focus_handle(cx).is_focused(window) => {
                    let typed = this.input.read(cx).value();
                    if typed != this.value {
                        this.open(Some(typed), window, cx);
                    }
                }
                TextInputEvent::Blur => {
                    this.close(cx);
                    this.commit_typed(cx);
                }
                _ => {}
            }),
            cx.on_focus_in(&focus, window, |this: &mut Self, window, cx| this.prefetch(window, cx)),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if !window.is_window_active() {
                    this.close(cx);
                }
            }),
        ];
        SuggestField {
            label: label.into(),
            value,
            input,
            source: None,
            available: false,
            load: Load::Unloaded,
            asked: 0,
            fetch: None,
            loading_timer: None,
            wants_open: false,
            show_loading: false,
            list: None,
            writing: false,
            disabled: None,
            inherited: false,
            height: None,
            enter_through: false,
            bounds: Bounds::default(),
            boxed: false,
            hovered: false,
            opened_at: None,
            _subscriptions: subscriptions,
        }
    }

    /// Where the values come from (`None`: nothing to offer). The values already loaded are forgotten.
    pub fn set_source(&mut self, source: Option<SuggestSource>, available: bool, cx: &mut Context<Self>) {
        self.source = source;
        self.available = available;
        self.invalidate(cx);
    }

    /// The values may have changed (the folder, the model): load them again next time.
    pub fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        self.fetch = None;
        self.load = Load::Unloaded;
        self.close(cx);
        cx.notify();
    }

    pub fn value(&self) -> &SharedString {
        &self.value
    }

    /// The committed value. Typing in progress is dropped.
    pub fn set_value(&mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let value = value.into();
        if value == self.value && self.input.read(cx).value() == value {
            return;
        }
        self.value = value.clone();
        self.writing = true;
        self.input.update(cx, |input, cx| input.set_value(value, window, cx));
        self.writing = false;
        self.close(cx);
    }

    /// The accessible name.
    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let label = label.into();
        if self.label != label {
            self.label = label;
            cx.notify();
        }
    }

    /// The field's height (a form row's by default).
    pub fn set_height(&mut self, height: Pixels, cx: &mut Context<Self>) {
        self.height = Some(height);
        cx.notify();
    }

    /// With this on, an Enter that had no list to close also goes to the field's parent, after the field committed
    /// what was typed.
    pub fn set_enter_through(&mut self, through: bool) {
        self.enter_through = through;
    }

    /// What the field shows now, typed or committed.
    pub fn text(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    /// Takes the keyboard with the whole value selected.
    pub fn focus_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        self.input.update(cx, |input, cx| input.select_all(window, cx));
    }

    /// Whether the suggestion list (or its "Loading…") is open.
    pub fn is_list_open(&self) -> bool {
        self.is_open()
    }

    /// Draws the field boxed at rest: the full well, its hairline and its suggestions button always showing. Off (the default)
    /// it is quiet in a property row, the value on a whisper of a recess, and the well, its edge and its suggestions button come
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

    pub fn set_disabled(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        self.disabled = reason;
        self.close(cx);
    }

    /// What was typed differs from the committed value.
    pub fn has_typing(&self, cx: &App) -> bool {
        self.input.read(cx).value() != self.value
    }

    /// Esc (list closed) or Ctrl+Z with typing pending puts the committed value back. Returns whether there was any.
    pub fn discard_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.has_typing(cx) {
            return false;
        }
        let value = self.value.clone();
        self.writing = true;
        self.input.update(cx, |input, cx| input.set_value(value, window, cx));
        self.writing = false;
        self.close(cx);
        true
    }

    fn can_suggest(&self) -> bool {
        self.available && self.source.is_some() && self.disabled.is_none()
    }

    /// Whether ▾ shows: a source and an install, and the source isn't known to offer nothing.
    fn offers(&self) -> bool {
        self.can_suggest() && !matches!(&self.load, Load::Ready(s) if s.items.is_empty())
    }

    /// Hover or focus: start loading so the list is there when asked for.
    fn prefetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.load, Load::Unloaded) && self.can_suggest() {
            self.load(window, cx);
        }
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else { return };
        self.asked += 1;
        let asked = self.asked;
        self.load = Load::Loading;
        let answer = source(window, cx);
        self.fetch = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                if this.asked != asked {
                    return;
                }
                this.load = Load::Ready(answer);
                this.show_loading = false;
                this.loading_timer = None;
                if this.wants_open {
                    let typed = this.typed_filter(cx);
                    this.open(typed, window, cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The typed text when it narrows the list, none when the list is whole.
    fn typed_filter(&self, cx: &App) -> Option<SharedString> {
        let typed = self.input.read(cx).value();
        (typed != self.value).then_some(typed)
    }

    /// Opens the list: all values (`narrow` none) or the ones containing `narrow`.
    fn open(&mut self, narrow: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_suggest() {
            return;
        }
        self.wants_open = true;
        match &self.load {
            Load::Unloaded => {
                self.load(window, cx);
                self.start_loading_timer(cx);
            }
            Load::Loading => self.start_loading_timer(cx),
            Load::Ready(ready) => {
                let query = narrow.as_ref().map(|n| n.to_lowercase()).filter(|n| !n.is_empty());
                let items: Vec<SharedString> = ready
                    .items
                    .iter()
                    .filter(|i| query.as_ref().is_none_or(|q| i.to_lowercase().contains(q.as_str())))
                    .cloned()
                    .collect();
                let mut scroll = ListScroll::default();
                let mut highlight = None;
                if query.is_none() {
                    // The whole list opens on the current value.
                    highlight = items.iter().position(|i| i.eq_ignore_ascii_case(&self.value));
                    if let Some(h) = highlight {
                        scroll.centre(h, items.len());
                    }
                }
                self.list = Some(Open { items, highlight, scroll });
                self.opened_at = Some(self.bounds.origin);
            }
        }
        cx.notify();
    }

    fn start_loading_timer(&mut self, cx: &mut Context<Self>) {
        let asked = self.asked;
        self.loading_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            this.update(cx, |this, cx| {
                if this.asked == asked && matches!(this.load, Load::Loading) {
                    this.show_loading = true;
                    this.opened_at = Some(this.bounds.origin);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let was_open = self.is_open();
        self.wants_open = false;
        self.show_loading = false;
        self.loading_timer = None;
        self.list = None;
        self.opened_at = None;
        if was_open {
            cx.notify();
        }
    }

    fn is_open(&self) -> bool {
        self.list.is_some() || self.show_loading
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wants_open {
            self.close(cx);
        } else {
            self.open(None, window, cx);
        }
    }

    fn commit_typed(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        if text != self.value {
            self.value = text.clone();
            cx.emit(SuggestEvent::Commit(text));
        }
    }

    fn accept(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.list.as_ref().and_then(|l| l.items.get(index)).cloned() else { return };
        self.close(cx);
        self.writing = true;
        self.input.update(cx, |input, cx| {
            input.set_value(item.clone(), window, cx);
            input.select_all(window, cx);
        });
        self.writing = false;
        if item != self.value {
            self.value = item.clone();
            cx.emit(SuggestEvent::Commit(item));
        }
    }

    /// ↑/↓ with the list open: the highlight moves and its value is written into the field, uncommitted.
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.list.as_mut() else { return };
        let len = list.items.len();
        if len == 0 {
            return;
        }
        let next = match list.highlight {
            Some(i) => i.saturating_add_signed(by).min(len - 1),
            None if by > 0 => 0,
            None => len - 1,
        };
        list.highlight = Some(next);
        list.scroll.reveal(next, len);
        let value = list.items[next].clone();
        self.writing = true;
        self.input.update(cx, |input, cx| input.set_value(value, window, cx));
        self.writing = false;
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = &k.modifiers;
        match (k.key.as_str(), m.alt, m.control || m.shift || m.platform) {
            ("down", true, false) | ("f4", false, false) => self.toggle(window, cx),
            ("up", true, false) => self.close(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette;
        let (_, _, _, mono) = crate::tokens::Text::Mono.metrics();
        let width = self.bounds.size.width.max(px(180.));
        let card = popup::card(cx)
            .id("suggestions")
            .role(Role::ListBox)
            .aria_label("Suggestions")
            .test_support()
            .w(width)
            .text_size(px(crate::tokens::Text::Mono.size_px()))
            .text_color(p.fg.hsla())
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // The field's own ▾ toggles the list itself.
                if !this.bounds.contains(&event.position) {
                    this.close(cx);
                }
            }));
        let message = |text: SharedString| div().h(px(LINE)).px(px(12.)).flex().items_center().text_color(p.subtle.hsla()).child(text);
        let Some(list) = self.list.as_ref() else {
            return card.child(message("Loading…".into())).into_any_element();
        };
        if list.items.is_empty() {
            let text = match &self.load {
                Load::Ready(ready) if ready.items.is_empty() => ready.empty.clone(),
                _ => SharedString::from("No matches"),
            };
            return card.child(message(text)).into_any_element();
        }
        let len = list.items.len();
        let (range, offset) = list.scroll.visible(len);
        let rows = range
            .map(|i| {
                let highlighted = list.highlight == Some(i);
                let item = list.items[i].clone();
                let row = div()
                    .id(("suggestion", i))
                    .role(Role::ListBoxOption)
                    .aria_label(item.clone())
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
                    .child(div().flex_1().min_w_0().truncate().font_family(mono.family()).child(item))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.accept(i, window, cx);
                        }),
                    );
                if highlighted { row.bg(p.accent.with_alpha(0.18).hsla()) } else { row.hover(move |s| s.bg(p.hover.hsla())) }
                    .into_any_element()
            })
            .collect();
        card.on_scroll(cx.listener(move |this, event, _, cx| {
            if let Some(list) = this.list.as_mut() {
                list.scroll.wheel(popup::wheel_lines(event), len);
            }
            cx.stop_propagation();
            cx.notify();
        }))
        .child(popup::window(rows, offset, len))
        .into_any_element()
    }
}

impl Render for SuggestField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let entity = cx.entity();
        let hover = cx.entity();
        let wide = f32::from(self.bounds.size.width) >= BUTTON_MIN_WIDTH || self.bounds.size.width == px(0.);
        let shown = self.boxed || self.hovered || self.is_open() || self.input.read(cx).focus_handle(cx).is_focused(window);
        let mut input = TextBox::new(&self.input).aria_label(self.label.clone()).disabled(self.disabled.is_some()).ghost(!self.boxed);
        if wide && self.offers() {
            let all = div()
                .id("all")
                .role(Role::Button)
                .aria_label("Suggestions (Alt+↓)")
                .test_support()
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::tokens::Radius::Xs.px())
                .cursor_pointer()
                .text_color(p.muted.hsla())
                .hover(move |s| s.bg(p.hover.hsla()).text_color(p.fg.hsla()))
                .tooltip(super::tip("Suggestions (Alt+↓)"))
                // The chevron stays, quietly, so the field reads as one that offers names.
                .when(!shown, |d| d.text_color(p.subtle.hsla()).group_hover(super::ROW_GROUP, move |s| s.text_color(p.muted.hsla())))
                .child(Icon::ChevronDown.xsmall())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let focus = this.input.read(cx).focus_handle(cx);
                        if !focus.is_focused(window) {
                            focus.focus(window, cx);
                        }
                        this.toggle(window, cx);
                    }),
                );
            input = input.suffix(all);
        }
        let mut input = super::mono_input(input, self.height.unwrap_or_else(super::field_height));
        if self.inherited {
            input = input.text_color(p.subtle.hsla());
        }
        let mut wrap = div()
            .id("suggest")
            .relative()
            .w_full()
            .on_key_down(cx.listener(Self::key_down))
            .on_hover(move |hovered, window, cx| {
                hover.update(cx, |this, cx| {
                    if this.hovered != *hovered {
                        this.hovered = *hovered;
                        cx.notify();
                    }
                    if *hovered {
                        this.prefetch(window, cx);
                    }
                });
            })
            .on_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.list.as_ref().is_some_and(|l| !l.items.is_empty()) {
                    this.step(1, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.list.as_ref().is_some_and(|l| !l.items.is_empty()) {
                    this.step(-1, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Enter, window, cx| {
                let was_open = this.is_open();
                this.close(cx);
                this.commit_typed(cx);
                this.input.update(cx, |input, cx| input.select_all(window, cx));
                if this.enter_through && !was_open {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.is_open() {
                    this.close(cx);
                } else if !this.discard_typing(window, cx) {
                    cx.propagate();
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
