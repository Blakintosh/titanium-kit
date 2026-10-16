//! `SlotList`: what draws on each surface of a model, and what overrides it (a model's `skinOverride`).

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement as _, Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};
use gpui_kit::component::input::Escape;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

use super::reference::{RefEvent, RefField, RefSource};
use crate::controls::Badge;
use crate::icon::Icon;
use crate::menu::{MenuButton, MenuEntry};
use crate::theme::{Intent, Kind, Theme};
use crate::tokens::{ControlSize, Radius, Text};

/// One surface: the material the model draws there, and the material that replaces it, if one does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    /// The model's own material on the surface (what the override line names on its left).
    pub surface: SharedString,
    /// The override: a material name, or `nodraw` to hide the surface.
    pub replacement: Option<SharedString>,
    /// The material that draws (the override, else the model's) names an asset that exists.
    pub exists: bool,
}

impl Slot {
    pub fn hidden(&self) -> bool {
        self.replacement.as_ref().is_some_and(|r| r.eq_ignore_ascii_case("nodraw"))
    }

    /// What draws on the surface.
    pub fn drawn(&self) -> &SharedString {
        self.replacement.as_ref().unwrap_or(&self.surface)
    }
}

/// What a [`SlotList`] asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotEvent {
    /// A slot's override changed: a material, `nodraw`, or `None` to use the model's again.
    Set { surface: SharedString, replacement: Option<SharedString> },
    /// Open the material that draws on a slot.
    Open(SharedString),
}

/// One slot's height and how many show before the list scrolls.
const ROW: f32 = 39.;
const MAX_ROWS: usize = 20;
const SCROLLBAR_ROOM: f32 = 14.;

/// The surfaces of a model, each with the material that draws there. A surface can be overridden with another
/// material, hidden (`nodraw`) or put back to the model's own; an override shows the model's material struck through
/// under it, with an "Override" or "Hidden" chip.
///
/// Keys: ↑/↓ walk the slots (and leave the list at either end); Enter or Space chooses a material for the slot
/// (Enter commits and returns to the slot, Esc puts the old one back); Delete uses the model's material again.
/// Clicking the name opens the material.
///
/// # Use when
/// A list of the model's surfaces whose materials can be replaced one by one.
/// # Don't use when
/// The list is free text: use `LineListEditor`.
pub struct SlotList {
    label: SharedString,
    slots: Vec<Slot>,
    kind: Option<Kind>,
    source: RefSource,
    /// The slot the keyboard is on.
    at: usize,
    /// The slot whose material is being chosen, and its field.
    choosing: Option<(usize, Entity<RefField>)>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    disabled: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SlotEvent> for SlotList {}

impl Focusable for SlotList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SlotList {
    pub fn new(label: impl Into<SharedString>, kind: impl Into<Option<Kind>>, source: RefSource, slots: Vec<Slot>, cx: &mut Context<Self>) -> Self {
        SlotList {
            label: label.into(),
            slots,
            kind: kind.into(),
            source,
            at: 0,
            choosing: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            disabled: None,
            _subscriptions: Vec::new(),
        }
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    pub fn set_slots(&mut self, slots: Vec<Slot>, cx: &mut Context<Self>) {
        if self.slots != slots {
            self.slots = slots;
            self.at = self.at.min(self.slots.len().saturating_sub(1));
            if self.choosing.as_ref().is_some_and(|(i, _)| *i >= self.slots.len()) {
                self.choosing = None;
            }
            cx.notify();
        }
    }

    pub fn set_disabled(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        self.disabled = reason;
        self.choosing = None;
        cx.notify();
    }

    /// The keyboard is on the list or in the field choosing a material.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
            || self.choosing.as_ref().is_some_and(|(_, f)| f.read(cx).focus_handle(cx).is_focused(window))
    }

    fn editable(&self) -> bool {
        self.disabled.is_none()
    }

    fn set(&mut self, i: usize, replacement: Option<SharedString>, cx: &mut Context<Self>) {
        let Some(slot) = self.slots.get(i) else { return };
        if slot.replacement == replacement || !self.editable() {
            return;
        }
        cx.emit(SlotEvent::Set { surface: slot.surface.clone(), replacement });
    }

    /// Replace ▾ → Choose material…: the slot's field takes the keyboard with its text selected and the full list open.
    fn choose(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.slots.get(i).cloned() else { return };
        if !self.editable() {
            return;
        }
        self.at = i;
        let value = slot.replacement.clone().unwrap_or_else(|| slot.surface.clone());
        let source = self.source.clone();
        let (kind, label) = (self.kind, self.label.clone());
        let field = cx.new(|cx| RefField::new(label, kind, "material", value, source, window, cx));
        let surface = slot.surface.clone();
        let events = cx.subscribe_in(&field, window, move |this: &mut Self, _, event: &RefEvent, window, cx| match event {
            RefEvent::Commit(name) => {
                let name = name.trim();
                this.set(i, (!name.is_empty()).then(|| SharedString::from(name.to_owned())), cx);
                this.end_choosing(window, cx);
            }
            RefEvent::Follow(name) => cx.emit(SlotEvent::Open(name.clone())),
        });
        let blur = {
            let handle = field.read(cx).focus_handle(cx);
            cx.on_blur(&handle, window, move |this: &mut Self, window, cx| {
                // Leaving the field (after its own commit) ends choosing.
                if this.choosing.as_ref().is_some_and(|(at, _)| *at == i) {
                    this.choosing = None;
                    let _ = (&surface, window);
                    cx.notify();
                }
            })
        };
        self._subscriptions = vec![events, blur];
        field.update(cx, |f, cx| f.begin_choosing(window, cx));
        self.choosing = Some((i, field));
        cx.notify();
    }

    /// Enter or Esc in the choosing field: back to the slot, the keyboard on the list.
    fn end_choosing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choosing = None;
        self._subscriptions.clear();
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn walk(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let to = if down { self.at + 1 } else { self.at.wrapping_sub(1) };
        if to >= self.slots.len() {
            return false;
        }
        self.at = to;
        self.scroll.scroll_to_item(to);
        cx.notify();
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing.is_some() {
            return;
        }
        let k = &event.keystroke;
        if k.modifiers.modified() {
            return;
        }
        match k.key.as_str() {
            "down" | "up" if self.walk(k.key == "down", cx) => {}
            "enter" | "space" => self.choose(self.at, window, cx),
            "delete" | "backspace" => self.set(self.at, None, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    #[allow(clippy::too_many_lines, reason = "one slot: its glyph, names, chip and menu")]
    fn render_slot(&self, i: usize, room: gpui_kit::Pixels, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let p = Theme::get(cx).palette;
        let slot = &self.slots[i];
        let (_, _, _, mono) = Text::Mono.metrics();
        let hidden = slot.hidden();
        let overridden = slot.replacement.is_some();
        let selected = self.at == i && self.focus.contains_focused(window, cx);
        let drawn = slot.drawn().clone();
        let entity = cx.entity();

        let glyph = div()
            .flex_none()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(Radius::Sm.px())
            .bg(p.sunken.hsla())
            .border_1()
            .border_color(p.border.hsla())
            .text_color(if hidden { p.subtle.hsla() } else { self.kind.map_or(p.subtle, |k| p.kind(k)).hsla() })
            .child(if hidden { Icon::EyeOff.small() } else { Icon::Material.small() });

        let name_text = div()
            .truncate()
            .font_family(mono.family())
            .text_size(px(12.5))
            .text_color(if hidden { p.subtle.hsla() } else if slot.exists { p.fg.hsla() } else { p.danger.hsla() })
            .child(drawn.clone());
        let can_open = !hidden && slot.exists;
        let name = div()
            .id(("slot-name", i))
            .min_w_0()
            .child(name_text)
            .tooltip(super::tip(if hidden {
                SharedString::from("Hidden: nothing draws on this surface")
            } else if slot.exists {
                SharedString::from(format!("Open {drawn}"))
            } else {
                SharedString::from(format!("No material named ‘{drawn}’"))
            }));
        let name = if can_open {
            name.cursor_pointer().on_mouse_down(MouseButton::Left, {
                let entity = entity.clone();
                let drawn = drawn.clone();
                move |_, _, cx| {
                    cx.stop_propagation();
                    entity.update(cx, |_, cx| cx.emit(SlotEvent::Open(drawn.clone())));
                }
            })
        } else {
            name
        };
        let struck = overridden.then(|| {
            div()
                .truncate()
                .font_family(mono.family())
                .text_size(px(11.))
                .text_color(p.subtle.hsla())
                .line_through()
                .child(slot.surface.clone())
        });
        let names = match &self.choosing {
            Some((at, field)) if *at == i => div().flex_1().min_w_0().child(field.clone()),
            _ => div().flex_1().min_w_0().flex().flex_col().child(name).children(struck),
        };
        let chip = overridden.then(|| if hidden { Badge::new("Hidden") } else { Badge::new("Override").intent(Intent::Accent) });

        let editable = self.editable();
        let entries = vec![
            {
                let entity = entity.clone();
                MenuEntry::item("Choose material…", move |window, cx| entity.update(cx, |e, cx| e.choose(i, window, cx)))
            },
            {
                let entity = entity.clone();
                MenuEntry::item("Hide (nodraw)", move |_, cx| {
                    entity.update(cx, |e, cx| e.set(i, Some(SharedString::from("nodraw")), cx));
                })
                .disabled(hidden.then_some("already hidden"))
            },
            {
                let entity = entity.clone();
                MenuEntry::item("Use the model's material", move |_, cx| entity.update(cx, |e, cx| e.set(i, None, cx)))
                    .disabled((!overridden).then_some("not overridden"))
            },
            {
                let entity = entity.clone();
                let drawn = drawn.clone();
                MenuEntry::item("Open material", move |_, cx| {
                    entity.update(cx, |_, cx| cx.emit(SlotEvent::Open(drawn.clone())));
                })
                .disabled((!can_open).then_some(if hidden { "hidden" } else { "no such material" }))
            },
        ];
        let replace = editable.then(|| MenuButton::new(("replace", i), "Replace", entries).size(ControlSize::Compact).outlined());

        div()
            .id(("slot", i))
            .role(Role::ListItem)
            .aria_label(drawn)
            .test_support()
            .h(px(ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(4.))
            .pr(room)
            .rounded(Radius::Sm.px())
            .when_selected(selected, p.accent.with_alpha(0.12).hsla())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.at = i;
                    if this.choosing.is_none() {
                        this.focus.focus(window, cx);
                    }
                    cx.notify();
                }),
            )
            .child(glyph)
            .child(names)
            .children(chip)
            .children(replace)
            .into_any_element()
    }
}

trait WhenSelected: gpui_kit::Styled + Sized {
    fn when_selected(self, selected: bool, color: gpui_kit::Hsla) -> Self {
        if selected { self.bg(color) } else { self }
    }
}

impl<E: gpui_kit::Styled> WhenSelected for E {}

impl Render for SlotList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (caption, caption_line, _, ui) = Text::Caption.metrics();
        let scrolls = self.slots.len() > MAX_ROWS;
        let room = if scrolls { px(SCROLLBAR_ROOM) } else { px(0.) };
        let rows: Vec<gpui_kit::AnyElement> = (0..self.slots.len()).map(|i| self.render_slot(i, room, window, cx)).collect();
        let header = div()
            .flex()
            .gap(px(8.))
            .px(px(4.))
            .pr(room)
            .text_size(caption)
            .line_height(caption_line)
            .font_family(ui.family())
            .text_color(p.subtle.hsla())
            .child(div().w(px(28.)).flex_none())
            .child(div().flex_1().child("Material in model"))
            .child(div().flex_none().child("Override"));
        let body = div().id("slots").flex().flex_col().overflow_y_scroll().track_scroll(&self.scroll).children(rows);
        let body = if scrolls {
            div()
                .relative()
                .h(px(ROW * MAX_ROWS as f32))
                .child(body.size_full())
                .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always))
                .into_any_element()
        } else {
            body.into_any_element()
        };
        div()
            .id("slot-list")
            .role(Role::List)
            .aria_label(self.label.clone())
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.choosing.is_some() {
                    this.end_choosing(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(header)
            .child(body)
    }
}
