//! L2 controls drawn from tokens: Checkbox, Segmented, Badge, FilterChip, StatusPill, Kbd, ProgressLine,
//! EmptyState.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt, Toggled, Window, div, px, relative,
};

use crate::focus::FocusRing as _;
use crate::icon::Icon;
use crate::theme::{Fg, Intent, Theme};
use crate::tokens::{Radius, Space, Text};

type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type PickHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type ActionHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A labelled checkbox.
///
/// # Use when
/// A choice inside a form or a list (build steps, mod zones).
/// # Don't use when
/// The setting applies immediately app-wide: use `Switch`.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    label: SharedString,
    name: Option<SharedString>,
    checked: bool,
    disabled: Option<SharedString>,
    mono: bool,
    label_hidden: bool,
    mixed: bool,
    switch: bool,
    handle: Option<gpui_kit::FocusHandle>,
    tooltip: Option<SharedString>,
    on_toggle: Option<ToggleHandler>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Self {
        Checkbox {
            id: id.into(),
            label: label.into(),
            name: None,
            checked,
            disabled: None,
            mono: false,
            label_hidden: false,
            mixed: false,
            switch: false,
            handle: None,
            tooltip: None,
            on_toggle: None,
        }
    }
    /// A tooltip over the box and its label (Radiant's check boxes that say more than their caption, "Cinematic Camera View" with "Toggle
    /// Cinematic Camera Mode"). Shown whether or not the box can be toggled.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    /// Drawn as a small switch (a pill with a knob) rather than a box: a record table's On/Off cell.
    pub fn switch(mut self) -> Self {
        self.switch = true;
        self
    }
    /// The keyboard target, when the app needs to move the keyboard here itself.
    pub fn focus_handle(mut self, handle: gpui_kit::FocusHandle) -> Self {
        self.handle = Some(handle);
        self
    }
    /// Neither checked nor unchecked: a "select all" box over a list some of whose rows are ticked. Drawn with a
    /// dash; a click reports `true` (the app decides what that means, usually "all").
    pub fn mixed(mut self) -> Self {
        self.mixed = true;
        self
    }
    /// The accessible name when the visible label isn't it: a row whose box says "On" or "Off" names the property
    /// ("Do Not Damage Owner"); the state is the check box's toggle state, not its name.
    pub fn accessible_name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }
    /// The box alone, in a row that already shows what it's for (a dvar's value cell). The label stays its
    /// accessible name.
    pub fn label_hidden(mut self) -> Self {
        self.label_hidden = true;
        self
    }
    /// Show the label in the data face (zone names, file names).
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let can_toggle = self.disabled.is_none() && self.on_toggle.is_some();
        let focus = match &self.handle {
            Some(h) => h.clone().tab_index(0).tab_stop(can_toggle),
            None => crate::focus::handle(&self.id, can_toggle, window, cx),
        };
        let p = &Theme::get(cx).palette;
        let (size, line, weight, face) = if self.mono { Text::Mono.metrics() } else { Text::Body.metrics() };
        let mut boxed = div().size(px(14.)).rounded(Radius::Xs.px()).flex().items_center().justify_center();
        boxed = if self.switch {
            // A 24 × 14 pill; the knob sits at the end when on.
            let knob = div().size(px(10.)).rounded(px(5.)).bg(if self.checked { p.on(Intent::Accent).hsla() } else { p.muted.hsla() });
            let mut track = div().w(px(24.)).h(px(14.)).rounded(px(7.)).px(px(2.)).flex().items_center();
            track = if self.checked {
                track.justify_end().bg(p.accent.hsla())
            } else {
                track.justify_start().border_1().border_color(p.border_strong.hsla()).bg(p.raised.hsla())
            };
            track.child(knob)
        } else if self.mixed {
            boxed.bg(p.accent.hsla()).text_color(p.on(Intent::Accent).hsla()).child(Icon::Minus.xsmall())
        } else if self.checked {
            boxed.bg(p.accent.hsla()).text_color(p.on(Intent::Accent).hsla()).child(Icon::Check.xsmall())
        } else {
            boxed.border_1().border_color(p.border_strong.hsla()).bg(p.raised.hsla())
        };
        let (checked, mixed) = (self.checked, self.mixed);
        let mut el = div()
            .id(self.id)
            .role(Role::CheckBox)
            .aria_label(self.name.clone().unwrap_or_else(|| self.label.clone()))
            .aria_toggled(if mixed {
                Toggled::Mixed
            } else if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
                        .rounded(Radius::Xs.px())
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .min_h(px(24.))
            .text_size(size)
            .line_height(line)
            .font_weight(weight)
            .font_family(face.family())
            .text_color(p.fg.hsla())
            .child(boxed)
            .children((!self.label_hidden).then_some(self.label));
        if let Some(tip) = self.tooltip {
            el = el.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
        }
        if let Some(reason) = self.disabled {
            // The reason is for screen readers; a sighted user sees the dimmed label.
            el = el.opacity(0.45).aria_description(reason);
        } else if let Some(handler) = self.on_toggle {
            let keyboard = handler.clone();
            let next = mixed || !checked;
            el = el.cursor_pointer().on_click(move |_, window, cx| handler(next, window, cx)).on_key_down(
                move |event, window, cx| {
                    // Space toggles a checkbox; Enter is left to the dialog's default button.
                    if crate::focus::is_press(event, &["space"]) {
                        cx.stop_propagation();
                        keyboard(next, window, cx);
                    }
                },
            );
        }
        el
    }
}

/// A labelled radio button: a round mark, filled when it is the group's choice. One per option; the app keeps which is chosen.
///
/// # Use when
/// Radiant's `QRadioButton` groups (the Texture Browser's All / All In Use / All In Use Top), where the options stay visible as a form.
/// # Don't use when
/// A compact switch of a view mode: use `Segmented`. A setting that is on or off: use `Checkbox`.
#[derive(IntoElement)]
pub struct Radio {
    id: ElementId,
    label: SharedString,
    chosen: bool,
    on_pick: Option<PickedHandler>,
}

type PickedHandler = Rc<dyn Fn(&mut Window, &mut App)>;

impl Radio {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, chosen: bool) -> Self {
        Radio { id: id.into(), label: label.into(), chosen, on_pick: None }
    }
    /// Runs when the button is clicked (or Space is pressed on it) while it is not the choice.
    pub fn on_pick(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Radio {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = crate::focus::handle(&self.id, self.on_pick.is_some(), window, cx);
        let p = &Theme::get(cx).palette;
        let (size, line, weight, face) = Text::Body.metrics();
        let ring = div().size(px(14.)).rounded(px(7.)).flex().items_center().justify_center().border_1().border_color(p.border_strong.hsla()).bg(p.raised.hsla());
        let ring = if self.chosen { ring.border_color(p.accent.hsla()).child(div().size(px(8.)).rounded(px(4.)).bg(p.accent.hsla())) } else { ring };
        let chosen = self.chosen;
        let mut el = div()
            .id(self.id)
            .role(Role::RadioButton)
            .aria_label(self.label.clone())
            .aria_selected(chosen)
            .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
            .rounded(Radius::Xs.px())
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .min_h(px(24.))
            .text_size(size)
            .line_height(line)
            .font_weight(weight)
            .font_family(face.family())
            .text_color(p.fg.hsla())
            .child(ring)
            .child(self.label);
        if let Some(handler) = self.on_pick {
            let keyboard = handler.clone();
            el = el.cursor_pointer().on_click(move |_, window, cx| {
                if !chosen {
                    handler(window, cx);
                }
            });
            el = el.on_key_down(move |event, window, cx| {
                if !chosen && crate::focus::is_press(event, &["space"]) {
                    cx.stop_propagation();
                    keyboard(window, cx);
                }
            });
        }
        el
    }
}

/// Mutually exclusive options in one row (Ents / Full, Low / Medium / High).
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    label: SharedString,
    options: Vec<SharedString>,
    selected: usize,
    compact: bool,
    counts: Vec<usize>,
    on_pick: Option<PickHandler>,
}

impl Segmented {
    /// `label` names the choice for accessibility ("Compile mode").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, options: Vec<SharedString>, selected: usize) -> Self {
        Segmented { id: id.into(), label: label.into(), options, selected, compact: false, counts: Vec::new(), on_pick: None }
    }
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// A count after each option's label, dimmer and in mono ("Uses 1"). One per option, in order; the label stays
    /// the option's text, so pass "Uses", not "Uses 1".
    pub fn counts(mut self, counts: Vec<usize>) -> Self {
        self.counts = counts;
        self
    }
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (selected, count, keys) = (self.selected, self.options.len(), self.on_pick.clone());
        let focus = crate::focus::handle(&self.id, keys.is_some(), window, cx);
        let p = Theme::get(cx).palette;
        let height = if self.compact { px(24.) } else { px(28.) };
        let (size, line, _, face) = if self.compact { Text::Caption.metrics() } else { Text::Body.metrics() };
        let counts = self.counts;
        let options = self.options.into_iter().enumerate().map(|(i, option)| {
            let selected = i == self.selected;
            let count = counts.get(i).copied();
            let name = count.map_or_else(|| option.clone(), |n| SharedString::from(format!("{option} {n}")));
            let handler = self.on_pick.clone();
            let mut seg = div()
                .id(i)
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_selected(selected)
                // UI Automation's SelectionItem for a radio button comes from its toggled state, not aria-selected.
                .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                .test_support()
                .h_full()
                .px(px(if self.compact { 8. } else { 10. }))
                .flex()
                .items_center()
                .text_color(if selected { p.accent.hsla() } else { p.muted.hsla() })
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .child(option)
                .children(count.map(|n| {
                    div()
                        .ml(px(6.))
                        .font_family(Text::MonoSmall.family())
                        .font_weight(gpui_kit::FontWeight::NORMAL)
                        .text_size(px(12.5))
                        .text_color(p.subtle.hsla())
                        .child(n.to_string())
                }));
            if i > 0 {
                seg = seg.border_l_1().border_color(p.border.hsla());
            }
            if selected {
                seg = seg.bg(p.accent.with_alpha(0.15).hsla());
            } else if let Some(handler) = handler {
                seg = seg.cursor_pointer().hover(move |s| s.bg(p.hover.hsla())).on_click(move |_, w, cx| handler(i, w, cx));
            }
            seg
        });
        // The group is a row inside a row, so a column parent (which stretches its children) can't stretch it: it
        // is as wide as its options and sits at the start.
        let group = div()
            .id(self.id)
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
                        // A radio group is one tab stop; the arrows pick within it, as in any Windows dialog.
            .on_key_down(move |event, window, cx| {
                let Some(pick) = &keys else { return };
                let next = match event.keystroke.key.as_str() {
                    "left" | "up" => selected.checked_sub(1),
                    "right" | "down" => (selected + 1 < count).then_some(selected + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(next) = next {
                    pick(next, window, cx);
                }
            })
            .flex()
            .h(height)
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(p.border_strong.hsla())
            .bg(p.raised.hsla())
            .overflow_hidden()
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .children(options);
        div().flex().child(group)
    }
}

/// A small label: `MAP`, `MOD`, `Published`, `Active`.
#[derive(IntoElement)]
pub struct Badge {
    text: SharedString,
    intent: Option<Intent>,
}

impl Badge {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Badge { text: text.into(), intent: None }
    }
    pub fn intent(mut self, intent: Intent) -> Self {
        self.intent = Some(intent);
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let (bg, fg) = match self.intent {
            Some(i) => (p.intent(i).with_alpha(0.16), p.intent(i)),
            None => (p.hover, p.muted),
        };
        let (_, _, _, face) = Text::MonoSmall.metrics();
        div()
            .flex_none()
            .self_center()
            .h(px(18.))
            .flex()
            .items_center()
            .px(px(5.))
            .rounded(Radius::Xs.px())
            .bg(bg.hsla())
            .text_color(fg.hsla())
            .text_size(px(10.5))
            .line_height(px(14.))
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .font_family(face.family())
            .child(self.text)
    }
}

/// A 6 px state dot: amber for "changed", rose for "has problems". Never decoration: it always has a label, which
/// is its accessible name and tooltip.
///
/// # Use when
/// A row or rail item needs to say it holds changes or problems without words (the editor's section rail).
/// # Don't use when
/// The state needs a count: use `Badge` or `FilterChip`.
/// # Example
/// ```ignore
/// Dot::new("changes", Intent::Caution, "2 changes")
/// ```
#[derive(IntoElement)]
pub struct Dot {
    id: ElementId,
    intent: Intent,
    kind: Option<crate::theme::Kind>,
    label: SharedString,
}

impl Dot {
    pub fn new(id: impl Into<ElementId>, intent: Intent, label: impl Into<SharedString>) -> Self {
        Dot { id: id.into(), intent, kind: None, label: label.into() }
    }

    /// A dot in an asset family's colour (the type glyph beside a name).
    pub fn kind(id: impl Into<ElementId>, kind: crate::theme::Kind, label: impl Into<SharedString>) -> Self {
        Dot { id: id.into(), intent: Intent::Accent, kind: Some(kind), label: label.into() }
    }
}

impl RenderOnce for Dot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let tip = self.label.clone();
        div()
            .id(self.id)
            .role(Role::Image)
            .aria_label(self.label)
            .test_support()
            .flex_none()
            .size(px(12.))
            .flex()
            .items_center()
            .justify_center()
            .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
            .child(div().size(px(6.)).bg(self.kind.map_or_else(|| p.intent(self.intent), |k| p.kind(k)).hsla()))
    }
}

/// A count that toggles a filter: "● 2 errors".
#[derive(IntoElement)]
pub struct FilterChip {
    id: ElementId,
    text: SharedString,
    intent: Intent,
    active: bool,
    enabled: bool,
    faint: bool,
    on_toggle: Option<ActionHandler>,
}

impl FilterChip {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, intent: Intent) -> Self {
        FilterChip { id: id.into(), text: text.into(), intent, active: false, enabled: true, faint: false, on_toggle: None }
    }
    /// A zero count reads faint (text and dot) until it is the active filter.
    pub fn faint(mut self, faint: bool) -> Self {
        self.faint = faint;
        self
    }
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// An empty chip can't filter to anything unless it's the active filter (so it can be switched off).
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn on_toggle(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for FilterChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let can_toggle = self.enabled && self.on_toggle.is_some();
        let focus = crate::focus::handle(&self.id, can_toggle, window, cx);
        let p = Theme::get(cx).palette;
        let faint = self.faint && !self.active;
        let color = if faint { p.subtle } else { p.intent(self.intent) };
        let (size, line, _, face) = Text::Body.metrics();
        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.text.clone())
            .aria_toggled(if self.active { Toggled::True } else { Toggled::False })
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
                        .h(px(24.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(Radius::Xs.px())
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(if self.active { color.hsla() } else if faint { p.subtle.hsla() } else { p.fg.hsla() })
            .child(div().size(px(6.)).bg(color.hsla()))
            .child(self.text);
        if self.active {
            el = el.bg(color.with_alpha(0.15).hsla());
        }
        if !self.enabled {
            el = el.opacity(0.45);
        } else if let Some(handler) = self.on_toggle {
            let keyboard = handler.clone();
            el = el.cursor_pointer().hover(move |s| s.bg(p.hover.hsla())).on_click(move |_, w, cx| handler(w, cx)).on_key_down(
                move |event, window, cx| {
                    if crate::focus::is_press(event, &["enter", "space"]) {
                        cx.stop_propagation();
                        keyboard(window, cx);
                    }
                },
            );
        }
        el
    }
}

/// A live state with an action: "● Game running · Close".
#[derive(IntoElement)]
pub struct StatusPill {
    text: SharedString,
    intent: Intent,
    action: Option<crate::button::Button>,
}

impl StatusPill {
    pub fn new(text: impl Into<SharedString>, intent: Intent) -> Self {
        StatusPill { text: text.into(), intent, action: None }
    }
    pub fn action(mut self, button: crate::button::Button) -> Self {
        self.action = Some(button);
        self
    }
}

impl RenderOnce for StatusPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let color = p.intent(self.intent);
        let (size, line, _, face) = Text::Caption.metrics();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(22.))
            .pl(px(8.))
            .pr(px(if self.action.is_some() { 2. } else { 8. }))
            .rounded(Radius::Xs.px())
            .bg(color.with_alpha(0.15).hsla())
            .text_color(color.hsla())
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .child(div().size(px(6.)).bg(color.hsla()))
            .child(self.text)
            .children(self.action)
    }
}

/// A keyboard shortcut, e.g. `Ctrl B`.
#[derive(IntoElement)]
pub struct Kbd {
    keys: SharedString,
}

impl Kbd {
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Kbd { keys: keys.into() }
    }
}

impl RenderOnce for Kbd {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let (_, _, _, face) = Text::MonoSmall.metrics();
        div()
            .flex_none()
            .self_center()
            .h(px(18.))
            .flex()
            .items_center()
            .px(px(5.))
            .rounded(Radius::Xs.px())
            .border_1()
            .border_color(p.border_strong.hsla())
            .bg(p.card.hsla())
            .text_color(p.muted.hsla())
            .text_size(px(10.5))
            .line_height(px(14.))
            .font_family(face.family())
            .child(self.keys)
    }
}

/// The 2 px progress line along the top of the status bar. `None` is indeterminate (a short segment).
#[derive(IntoElement)]
pub struct ProgressLine {
    fraction: Option<f32>,
}

impl ProgressLine {
    pub fn new(fraction: Option<f32>) -> Self {
        ProgressLine { fraction }
    }
}

impl RenderOnce for ProgressLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let fill = div().h_full().bg(p.accent.hsla());
        let fill = match self.fraction {
            Some(f) => fill.w(relative(f.clamp(0.0, 1.0))),
            None => fill.w(relative(0.18)),
        };
        div().h(px(2.)).w_full().child(fill)
    }
}

/// A designed empty state: mark, title, one sentence, at most one action.
#[derive(IntoElement)]
pub struct EmptyState {
    id: ElementId,
    title: SharedString,
    message: Option<SharedString>,
    action: Option<crate::button::Button>,
}

impl EmptyState {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        EmptyState { id: id.into(), title: title.into(), message: None, action: None }
    }
    pub fn message(mut self, message: impl Into<SharedString>) -> Self {
        self.message = Some(message.into());
        self
    }
    pub fn action(mut self, button: crate::button::Button) -> Self {
        self.action = Some(button);
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let mark = div()
            .size(px(96.))
            
            .bg(p.sunken.hsla())
            .border_1()
            .border_color(p.border.hsla())
            .flex()
            .items_center()
            .justify_center()
            .text_color(p.muted.hsla())
            .child(crate::mark::mark(crate::mark::MarkSize::Large, cx));
        div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title.clone())
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(Space::S3.px())
            .child(mark)
            .child(crate::primitives::text(Text::Display, self.title))
            .children(self.message.map(|m| div().max_w(px(460.)).child(crate::primitives::text(Text::Body, m).fg(Fg::Muted))))
            .children(self.action)
    }
}
