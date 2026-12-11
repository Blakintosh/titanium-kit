//! `SlotList`: what draws on each surface of a model, and what overrides it (a model's `skinOverride`).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::base::input::Escape;
use crate::menu_view::ContextMenuExt as _;
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, ImageSource, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render, RenderImage, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div, img, px,
};

use super::path::trim_front;
use super::reference::{RefEvent, RefField, RefSource};
use crate::controls::Badge;
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::theme::{Intent, Kind, Theme};
use crate::tokens::{Radius, Text};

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
/// A mono character's width as a fraction of its size: names are trimmed to the characters that fit.
const MONO_ADVANCE: f32 = 0.6;

/// `text` trimmed from the front to fit `width` at mono size `size`: a model's materials often share a long prefix and
/// differ at the end (`…_image_off`, `…_image_on`).
pub fn fit_front(text: &str, width: Pixels, size: f32) -> String {
    if f32::from(width) <= 0. {
        return text.to_owned();
    }
    let fit = (f32::from(width) / (size * MONO_ADVANCE)).floor() as usize;
    trim_front(text, fit.max(4))
}

/// The surfaces of a model, each with the material that draws there. A surface can be overridden with another
/// material, hidden (`nodraw`) or put back to the model's own; an override shows the model's material struck through
/// under it, with an "Override" or "Hidden" chip. Each slot has the colour map of what draws there as its swatch.
///
/// Keys: each slot's Replace button is its tab stop; Enter or Space opens its menu, Delete uses the model's material
/// again and ↑/↓ walk the slots (and leave the list at either end). Choose material… puts the slot's field in place of
/// its name with the text selected and every material listed: Enter commits and returns to Replace, Esc puts the old
/// one back and returns to Replace. Clicking the swatch or name opens the material; names trim from the front.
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
    /// The slot the keyboard (or the pointer) was last on.
    at: usize,
    /// The slot whose material is being chosen, and its field.
    choosing: Option<(usize, Entity<RefField>)>,
    /// The colour map of each material that has one, by lower-case name.
    thumbs: HashMap<String, Arc<RenderImage>>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// Each slot's Replace button: its tab stop, and where it is (for opening its menu from the keyboard).
    replace: Vec<(FocusHandle, Rc<Cell<Option<Bounds<Pixels>>>>)>,
    /// How wide the names column is, for trimming names from the front.
    names_width: Rc<Cell<Pixels>>,
    shown_names_width: Pixels,
    disabled: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SlotEvent> for SlotList {}

impl Focusable for SlotList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.replace.get(self.at).map_or_else(|| self.focus.clone(), |(f, _)| f.clone())
    }
}

impl SlotList {
    pub fn new(label: impl Into<SharedString>, kind: impl Into<Option<Kind>>, source: RefSource, slots: Vec<Slot>, cx: &mut Context<Self>) -> Self {
        let mut list = SlotList {
            label: label.into(),
            slots,
            kind: kind.into(),
            source,
            at: 0,
            choosing: None,
            thumbs: HashMap::new(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            replace: Vec::new(),
            names_width: Rc::new(Cell::new(px(0.))),
            shown_names_width: px(0.),
            disabled: None,
            _subscriptions: Vec::new(),
        };
        list.ensure_handles(cx);
        list
    }

    fn ensure_handles(&mut self, cx: &mut Context<Self>) {
        while self.replace.len() < self.slots.len() {
            self.replace.push((cx.focus_handle().tab_index(0).tab_stop(true), Rc::new(Cell::new(None))));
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
            self.ensure_handles(cx);
            cx.notify();
        }
    }

    /// The colour maps of the materials that have one, by name (the swatches). Anything else shows the material glyph.
    pub fn set_thumbs(&mut self, thumbs: HashMap<String, Arc<RenderImage>>, cx: &mut Context<Self>) {
        self.thumbs = thumbs;
        cx.notify();
    }

    pub fn set_disabled(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        self.disabled = reason;
        self.choosing = None;
        cx.notify();
    }

    /// The keyboard is on a slot or in the field choosing a material.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
            || self.replace.iter().any(|(f, _)| f.is_focused(window))
            || self.choosing.as_ref().is_some_and(|(_, f)| f.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The slot whose Replace button has the keyboard.
    pub fn focused_slot(&self, window: &Window) -> Option<usize> {
        self.replace.iter().position(|(f, _)| f.is_focused(window))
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
            cx.on_blur(&handle, window, move |this: &mut Self, _, cx| {
                // Leaving the field (after its own commit) ends choosing.
                if this.choosing.as_ref().is_some_and(|(at, _)| *at == i) {
                    this.choosing = None;
                    cx.notify();
                }
            })
        };
        self._subscriptions = vec![events, blur];
        field.update(cx, |f, cx| f.begin_choosing(window, cx));
        self.choosing = Some((i, field));
        cx.notify();
    }

    /// Enter or Esc in the choosing field: back to the slot, the keyboard on its Replace button.
    fn end_choosing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.choosing.take().map(|(i, _)| i);
        self._subscriptions.clear();
        if let Some(i) = at.or(Some(self.at)).filter(|i| *i < self.replace.len()) {
            self.at = i;
            self.replace[i].0.focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Esc in the choosing field: a list it has open is closed first; then the old name goes back and Replace has the
    /// keyboard again.
    fn escape_choosing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((_, field)) = self.choosing.clone() else { return false };
        if field.read(cx).is_list_open() {
            return false;
        }
        field.update(cx, |f, cx| f.discard_typing(window, cx));
        self.end_choosing(window, cx);
        true
    }

    /// Opens slot `i`'s Replace menu as a click on the button would.
    fn open_menu(&self, i: usize, window: &mut Window, cx: &mut App) {
        if let Some(bounds) = self.replace.get(i).and_then(|(_, b)| b.get()) {
            crate::menu::right_click_at(bounds.center(), window, cx);
        }
    }

    fn walk(&mut self, from: usize, down: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let to = if down { from + 1 } else { from.wrapping_sub(1) };
        if to >= self.slots.len() {
            return false;
        }
        self.at = to;
        self.scroll.scroll_to_item(to);
        self.replace[to].0.focus(window, cx);
        cx.notify();
        true
    }

    fn slot_key(&mut self, i: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let on_button = self.replace.get(i).is_some_and(|(f, _)| f.is_focused(window));
        let k = &event.keystroke;
        if self.choosing.is_some() || !on_button || k.modifiers.modified() {
            return;
        }
        match k.key.as_str() {
            "down" | "up" if self.walk(i, k.key == "down", window, cx) => {}
            "enter" | "space" if self.editable() => self.open_menu(i, window, cx),
            "delete" | "backspace" => self.set(i, None, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    #[allow(clippy::too_many_lines, reason = "one slot: its swatch, names, chip and menu")]
    fn render_slot(&self, i: usize, room: gpui_kit::Pixels, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let p = Theme::get(cx).palette;
        let slot = &self.slots[i];
        let (_, _, _, mono) = Text::Mono.metrics();
        let hidden = slot.hidden();
        let overridden = slot.replacement.is_some();
        let (handle, bounds_cell) = self.replace[i].clone();
        let drawn = slot.drawn().clone();
        let entity = cx.entity();
        let can_open = !hidden && slot.exists;
        let choosing_here = self.choosing.as_ref().is_some_and(|(at, _)| *at == i);

        // The swatch: the colour map of what draws here; the material glyph without one; an eye crossed out when hidden.
        let thumb = (!hidden).then(|| self.thumbs.get(&drawn.to_lowercase()).cloned()).flatten();
        let swatch = div()
            .flex_none()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(Radius::Xs.px())
            .overflow_hidden()
            .bg(p.sunken.hsla())
            .border_1()
            .border_color(p.border.hsla())
            .text_color(if hidden { p.subtle.hsla() } else { self.kind.map_or(p.subtle, |k| p.kind(k)).hsla() })
            .child(match thumb {
                Some(image) => img(ImageSource::Render(image)).size_full().into_any_element(),
                None if hidden => Icon::EyeOff.small().into_any_element(),
                None => Icon::Material.small().into_any_element(),
            });

        let width = self.shown_names_width;
        let name_text = div()
            .truncate()
            .font_family(mono.family())
            .text_size(px(crate::tokens::Text::Mono.size_px()))
            .text_color(if hidden { p.subtle.hsla() } else if slot.exists { p.fg.hsla() } else { p.danger.hsla() })
            // The name is part of the link: hovering the swatch or the name underlines it in the accent colour.
            .when(can_open && !choosing_here, |d| d.group_hover(SharedString::from(format!("slot-link-{i}")), move |s| s.text_color(p.accent.hsla()).underline()))
            .child(SharedString::from(fit_front(&drawn, width, 12.5)));
        let name = div().min_w_0().child(name_text);
        let struck = overridden.then(|| {
            div()
                .truncate()
                .font_family(mono.family())
                .text_size(px(crate::tokens::Text::Micro.size_px()))
                .text_color(p.subtle.hsla())
                .line_through()
                .child(SharedString::from(fit_front(&slot.surface, width, 11.)))
        });
        let tip = if hidden {
            SharedString::from("Hidden: nothing draws on this surface")
        } else if slot.exists {
            SharedString::from(format!("Open {drawn}"))
        } else {
            SharedString::from(format!("No material named ‘{drawn}’"))
        };
        let names = match &self.choosing {
            Some((at, field)) if *at == i => div().flex_1().min_w_0().child(field.clone()),
            _ => div().flex_1().min_w_0().flex().flex_col().child(name).children(struck),
        };
        // The swatch and the name are one link to the material.
        let mut face = div()
            .id(("slot-face", i))
            .role(Role::Button)
            .aria_label(if can_open { SharedString::from(format!("Open {drawn}")) } else { drawn.clone() })
            .test_support()
            .group(SharedString::from(format!("slot-link-{i}")))
            .flex_1().min_w_0().flex().items_center().gap(px(8.)).child(swatch).child(names);
        if !choosing_here {
            face = face.tooltip(super::tip(tip));
            if can_open {
                face = face.cursor_pointer().on_mouse_down(MouseButton::Left, {
                    let entity = entity.clone();
                    let drawn = drawn.clone();
                    move |_, _, cx| {
                        cx.stop_propagation();
                        entity.update(cx, |_, cx| cx.emit(SlotEvent::Open(drawn.clone())));
                    }
                });
            }
        }
        let chip = overridden.then(|| if hidden { Badge::new("Hidden") } else { Badge::new("Override").intent(Intent::Accent) });

        let editable = self.editable();
        let entries = Rc::new(vec![
            {
                let entity = entity.clone();
                MenuEntry::item("Choose material…", move |window, cx| {
                    // After the menu has handed the keyboard back, so the field keeps it.
                    let entity = entity.clone();
                    window.defer(cx, move |window, cx| entity.update(cx, |e, cx| e.choose(i, window, cx)));
                })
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
                    .hint("Delete")
                    .disabled((!overridden).then_some("not overridden"))
            },
            MenuEntry::Separator,
            {
                let entity = entity.clone();
                let drawn = drawn.clone();
                MenuEntry::item("Open material", move |_, cx| {
                    entity.update(cx, |_, cx| cx.emit(SlotEvent::Open(drawn.clone())));
                })
                .disabled((!can_open).then_some(if hidden { "hidden" } else { "no such material" }))
            },
        ]);
        let focused_button = handle.is_focused(window);
        let replace = editable.then(|| {
            let seen = bounds_cell.clone();
            div()
                .id(("replace", i))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("Replace {}", slot.surface)))
                .test_support()
                .track_focus(&handle)
                .flex_none()
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(Radius::Sm.px())
                // A button: a raised fill and a quiet hairline, firmer and lighter on hover, darker while pressed.
                .bg(p.raised.hsla())
                .border_1()
                .border_color(if focused_button { p.accent.hsla() } else { p.border.hsla() })
                .when(!crate::theme::forced_colors(cx), |d| d.shadow(crate::elevation::control(cx)))
                .text_size(px(crate::tokens::Text::Caption.size_px()))
                .text_color(p.fg.hsla())
                .cursor_pointer()
                .hover(move |s| {
                    let s = s.bg(p.hover.hsla());
                    if focused_button { s } else { s.border_color(p.border_strong.hsla()) }
                })
                .active(move |s| s.bg(p.sunken.hsla()))
                .tooltip(super::tip("Choose, hide or reset this material (Delete resets it)"))
                .on_prepaint(move |b, _, _| seen.set(Some(b)))
                .child("Replace")
                .child(div().text_color(p.subtle.hsla()).child(Icon::ChevronDown.xsmall()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.at = i;
                        this.replace[i].0.focus(window, cx);
                        crate::menu::right_click_at(event.position, window, cx);
                    }),
                )
                .context_menu(entries.clone())
        });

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
            .rounded(Radius::Xs.px())
            .hover(move |s| s.bg(p.hover.with_alpha(0.5).hsla()))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| this.slot_key(i, event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.at = i;
                    cx.notify();
                }),
            )
            .child(face)
            .children(chip)
            .children(replace)
            .into_any_element()
    }
}

impl Render for SlotList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (caption, caption_line, _, ui) = Text::Caption.metrics();
        self.ensure_handles(cx);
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
            .child(div().w(px(32.)).flex_none())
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
        // How wide a name may be: the list less the swatch, its gaps, and the chip and Replace button.
        let measured = self.names_width.clone();
        let entity = cx.entity();
        if self.shown_names_width != measured.get() {
            self.shown_names_width = measured.get();
        }
        div()
            .id("slot-list")
            .role(Role::List)
            .aria_label(self.label.clone())
            .test_support()
            .track_focus(&self.focus)
            // Before the choosing field sees it: Esc with its list closed puts the old name back, even when it was typed
            // over (the field would only throw the typing away).
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.escape_choosing(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_prepaint(move |bounds, window, cx| {
                // 32 swatch + 8 gap, then the Override chip (about 66) and the Replace button (about 84), with their gaps.
                let width = (bounds.size.width - px(32. + 8. + 8. + 66. + 8. + 84. + 8. + 14.)).max(px(0.));
                if (measured.get() - width).abs() > px(1.) {
                    measured.set(width);
                    let entity = entity.clone();
                    window.defer(cx, move |_, cx| entity.update(cx, |_, cx| cx.notify()));
                }
            })
            .w_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(header)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ap_prop_23_a_long_name_is_trimmed_from_the_front_to_the_width_it_has() {
        // A name that fits stays; one that doesn't keeps its end behind an ellipsis.
        let name = "mtl_wpn_t7_very_long_prefix_image_on";
        assert_eq!(fit_front(name, px(1000.), 12.5), name);
        let fitted = fit_front(name, px(150.), 12.5);
        assert!(fitted.starts_with('…') && fitted.ends_with("image_on"), "{fitted}");
        assert!(fitted.chars().count() as f32 * 12.5 * 0.6 <= 150., "{fitted}");
        assert_eq!(fit_front(name, px(0.), 12.5), name, "no width known yet: no trimming");
    }
}
