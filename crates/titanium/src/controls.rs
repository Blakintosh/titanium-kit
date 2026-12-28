//! L2 controls drawn from tokens: Checkbox, Segmented, Badge, FilterChip, StatusPill, Kbd, ProgressLine,
//! EmptyState.

use std::rc::Rc;
use gpui_kit::prelude::FluentBuilder as _;

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt, Toggled, Window, div, px, relative,
};

use crate::focus::{Control as _, FocusRing as _};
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
    dimmed: bool,
    label_hidden: bool,
    mixed: bool,
    switch: bool,
    handle: Option<gpui_kit::FocusHandle>,
    tooltip: Option<SharedString>,
    tab_stop: bool,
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
            dimmed: false,
            label_hidden: false,
            mixed: false,
            switch: false,
            handle: None,
            tooltip: None,
            tab_stop: true,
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
    /// Draws the label quietly (`subtle`) while still clickable (an inactive filter row whose checkbox is off).
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }
    /// Off in a list that is one Tab stop itself, whose own keys tick the current row.
    pub(crate) fn tab_stop(mut self, stop: bool) -> Self {
        self.tab_stop = stop;
        self
    }
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

/// The group name a control's parts read the pointer from: the whole row is the hit area, its mark shows the state.
const MARK_GROUP: &str = "titanium-mark";

/// Whether `focus` shows its ring now (keyboard focus). The ring is the control's always-present border in the accent;
/// hover and press restyle that border too and GPUI applies them after focus, so a control decides the ring itself.
fn ring(focus: &gpui_kit::FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
}

/// A checkbox's mark: the box (checked, mixed or empty) or, for `switch`, the track and its knob. Each answers the row's
/// pointer through [`MARK_GROUP`]: a firmer edge under it, a notch deeper while pressed.
fn check_mark(switch: bool, checked: bool, mixed: bool, disabled: bool, cx: &App) -> gpui_kit::AnyElement {
    let on = checked || mixed;
    let theme = Theme::get(cx);
    let (p, dark) = (theme.palette, theme.id.is_dark());
    let highlight = crate::button::fill_highlight(cx);
    // A 14 px mark, whole pixels at 100%: a 1 px edge round a 12 px well, or the accent fill with a 12 px glyph.
    if switch {
        // A 30 × 16 pill and a 12 px knob, 2 px in from either end (the 1 px edge and 1 px of padding): off it is a
        // recessed well with a quiet knob, on it is the accent with a soft halo and a white knob that stands on it.
        let forced = crate::theme::forced_colors(cx);
        let mut knob = div().id("knob").flex_none().size(px(12.)).rounded(Radius::Full.px());
        knob = if checked {
            if forced {
                knob.bg(p.on(Intent::Accent).hsla())
            } else {
                knob.bg(gpui_kit::hsla(0., 0., 1., 0.96)).shadow(vec![gpui_kit::BoxShadow {
                    color: gpui_kit::hsla(0., 0., 0., 0.35),
                    offset: gpui_kit::point(px(0.), px(1.)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                    inset: false,
                }])
            }
        } else {
            knob.bg(p.muted.hsla()).shadow(crate::elevation::control(cx)).group_hover(MARK_GROUP, move |s| s.bg(p.fg.hsla()))
        };
        let mut track = div().id("track").w(px(30.)).h(px(16.)).flex_none().rounded(Radius::Full.px()).px(px(1.)).flex().items_center().border_1();
        track = if disabled {
            knob = knob.bg(p.subtle.hsla()).shadow(Vec::new());
            track.bg(p.base.hsla()).border_color(p.border_strong.hsla()).when(checked, |t| t.justify_end())
        } else if checked {
            let mut track = track.justify_end().bg(p.accent.hsla()).border_color(p.accent.hsla());
            if !forced {
                let mut glow = vec![gpui_kit::BoxShadow {
                    color: p.accent.with_alpha(0.28).hsla(),
                    offset: gpui_kit::point(px(0.), px(0.)),
                    blur_radius: px(8.),
                    spread_radius: px(0.),
                    inset: false,
                }];
                glow.extend(highlight.clone());
                track = track.shadow(glow);
            }
            track.group_active(MARK_GROUP, move |s| s.bg(crate::button::notch(p.accent, -1.).hsla()).border_color(crate::button::notch(p.accent, -1.).hsla()).shadow(Vec::new()))
        } else {
            track
                .justify_start()
                .bg(p.sunken.hsla())
                .border_color(crate::elevation::pane_rim(cx))
                .shadow(crate::elevation::recessed(cx))
                .group_hover(MARK_GROUP, move |s| s.border_color(p.muted.hsla()))
                .group_active(MARK_GROUP, move |s| s.bg(crate::button::pressed_fill(&p, dark).hsla()))
        };
        track.child(knob).into_any_element()
    } else {
        let boxed = div().id("box").flex_none().size(px(14.)).rounded(Radius::Xs.px()).border_1().flex().items_center().justify_center();
        if disabled {
            return boxed
                .border_color(p.border_strong.hsla())
                .text_color(p.subtle.hsla())
                .children(on.then(|| if mixed { Icon::Minus.xsmall() } else { Icon::Check.xsmall() }))
                .into_any_element();
        }
        if on {
            let deeper = crate::button::notch(p.accent, -1.).hsla();
            let mut boxed = boxed
                .bg(p.accent.hsla())
                .border_color(p.accent.hsla())
                .text_color(p.on(Intent::Accent).hsla())
                .group_hover(MARK_GROUP, move |s| s.bg(crate::button::notch(p.accent, 1.).hsla()).border_color(crate::button::notch(p.accent, 1.).hsla()))
                .group_active(MARK_GROUP, move |s| s.bg(deeper).border_color(deeper).shadow(Vec::new()));
            if let Some(edge) = highlight {
                boxed = boxed.shadow(vec![edge]);
            }
            boxed.child(if mixed { Icon::Minus.xsmall() } else { Icon::Check.xsmall() }).into_any_element()
        } else {
            let edge = if dark { p.border_strong } else { p.subtle.with_alpha(0.55) };
            boxed
                .bg(p.sunken.hsla())
                .border_color(edge.hsla())
                .group_hover(MARK_GROUP, move |s| s.border_color(p.muted.hsla()))
                .group_active(MARK_GROUP, move |s| s.bg(crate::button::pressed_fill(&p, dark).hsla()).border_color(p.muted.hsla()))
                .into_any_element()
        }
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let off = self.disabled.is_some();
        let can_toggle = self.disabled.is_none() && self.on_toggle.is_some();
        let focus = match &self.handle {
            Some(h) => h.clone().tab_index(0).tab_stop(can_toggle),
            None => crate::focus::handle(&self.id, can_toggle && self.tab_stop, window, cx),
        };
        let p = Theme::get(cx).palette;
        let (size, line, weight, face) = if self.mono { Text::Mono.metrics() } else { Text::Body.metrics() };
        let on = self.checked || self.mixed;
        let mark = check_mark(self.switch, self.checked, self.mixed, self.disabled.is_some(), cx);
        // An On/Off cell (a toggle's mono label) says Off quietly, so the rows that are on stand out down a column.
        let quiet = self.dimmed || (self.mono && !on && self.label.as_ref() == "Off");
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
            .text_color(if quiet { p.subtle.hsla() } else { p.fg.hsla() })
            .child(mark)
            .children((!self.label_hidden).then_some(self.label));
        if self.label_hidden {
            el = el.min_w(px(24.)).justify_center();
        }
        if can_toggle {
            el = el.group(MARK_GROUP);
        }
        if let Some(tip) = self.disabled.clone().or(self.tooltip) {
            el = el.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
        }
        if let Some(reason) = self.disabled {
            el = el.text_color(p.subtle.hsla()).aria_description(reason);
        } else if let Some(handler) = self.on_toggle {
            let keyboard = handler.clone();
            let next = mixed || !checked;
            // GPUI also clicks a focused element when Enter or Space is released. Space has already toggled it on the
            // press and Enter isn't the checkbox's, so that keyboard click is dropped (T-042); a pointer click and UI
            // Automation's Invoke arrive as mouse clicks.
            el = el
                .cursor_pointer()
                .on_click(move |event, window, cx| {
                    if !event.is_keyboard() {
                        handler(next, window, cx);
                    }
                })
                .on_key_down(move |event, window, cx| {
                    // Space toggles a checkbox; Enter is left to the dialog's default button.
                    if crate::focus::is_press(event, &["space"]) {
                        cx.stop_propagation();
                        keyboard(next, window, cx);
                    }
                });
        }
        el.control(off)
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
        let can_pick = self.on_pick.is_some();
        let focus = crate::focus::handle(&self.id, can_pick, window, cx);
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let (size, line, weight, face) = Text::Body.metrics();
        // The checkbox's mark made round: a 14 px well with a 1 px edge, or the accent with a 6 px centre in the text
        // colour that sits on it.
        let ring = div().id("ring").flex_none().size(px(14.)).rounded(Radius::Full.px()).flex().items_center().justify_center().border_1();
        let ring = if self.chosen {
            let mut ring = ring
                .bg(p.accent.hsla())
                .border_color(p.accent.hsla())
                .child(div().size(px(6.)).rounded(Radius::Full.px()).bg(p.on(Intent::Accent).hsla()));
            if let Some(edge) = crate::button::fill_highlight(cx) {
                ring = ring.shadow(vec![edge]);
            }
            ring
        } else {
            ring.bg(p.sunken.hsla())
                .border_color(p.border_strong.hsla())
                .group_hover(MARK_GROUP, move |s| s.border_color(p.muted.hsla()))
                .group_active(MARK_GROUP, move |s| s.bg(crate::button::pressed_fill(&p, dark).hsla()).border_color(p.muted.hsla()))
        };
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
            // As a checkbox: Space picks on its press, Enter is left to the dialog, so GPUI's keyboard click on the
            // key's release is dropped (T-042).
            el = el.group(MARK_GROUP).cursor_pointer().on_click(move |event, window, cx| {
                if !chosen && !event.is_keyboard() {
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
        el.control(!can_pick)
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
    intents: Vec<Option<Intent>>,
    on_pick: Option<PickHandler>,
}

impl Segmented {
    /// `label` names the choice for accessibility ("Compile mode").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, options: Vec<SharedString>, selected: usize) -> Self {
        Segmented { id: id.into(), label: label.into(), options, selected, compact: false, counts: Vec::new(), intents: Vec::new(), on_pick: None }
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
    /// Emphasise a count in its intent colour. Without a count, use a small mark.
    /// The number remains readable with or without colour. Counts never grow a separate mark.
    pub fn intents(mut self, intents: Vec<Option<Intent>>) -> Self {
        self.intents = intents;
        self
    }
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

/// The group each segment is, so its thumb answers the pointer anywhere on the segment.
const SEGMENT_GROUP: &str = "titanium-segment";

/// Reserve the width of the largest count (normally All) for a whole filter group. A new
/// problem, or the tenth edit, must not displace another segment or fold the search box.
fn count_digits(counts: &[usize]) -> u32 {
    counts.iter().copied().max().unwrap_or(0).max(10).ilog10() + 1
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (selected, count, keys) = (self.selected, self.options.len(), self.on_pick.clone());
        let fixed = keys.is_none();
        let focus = crate::focus::handle(&self.id, !fixed, window, cx);
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let wear = crate::elevation::control(cx);
        // The tray's edge, the thumb's edge and the separators are one gossamer rim.
        let rim = crate::elevation::pane_rim(cx);
        let (whisper, clear) = (crate::primitives::whisper(cx), gpui_kit::transparent_black());
        // A press previews the choice: the thumb's raised fill without its edge in a dark theme, the hover fill in a
        // light one (where the thumb is white on a near-white track).
        let pressed = if dark { p.raised.hsla() } else { p.hover.hsla() };
        let height = if self.compact { px(24.) } else { px(28.) };
        let (size, line, _, face) = if self.compact { Text::Caption.metrics() } else { Text::Body.metrics() };
        let (counts, intents) = (self.counts, self.intents);
        // Source Code Pro advances 0.6 em per digit. Round the whole run up once.
        let count_width = px((count_digits(&counts) as f32 * Text::MonoSmall.size_px() * 0.6).ceil());
        let options = self.options.into_iter().enumerate().map(|(i, option)| {
            let selected = i == self.selected;
            let count = counts.get(i).copied();
            let intent = intents.get(i).copied().flatten();
            let name = count.map_or_else(|| option.clone(), |n| SharedString::from(format!("{option} {n}")));
            let handler = self.on_pick.clone();
            // The thumb is inset 2 px in the segment and drawn under its label, so the whole segment height stays the
            // hit area while the choice reads as a raised key in a sunken track.
            let mut thumb = div().id("thumb").absolute().top(px(2.)).bottom(px(2.)).left(px(2.)).right(px(2.)).rounded(Radius::Xs.px()).border_1();
            thumb = if selected {
                thumb.bg(p.raised.hsla()).border_color(rim).shadow(wear.clone())
            } else if handler.is_some() {
                thumb.border_color(clear).group_hover(SEGMENT_GROUP, move |s| s.bg(whisper)).group_active(SEGMENT_GROUP, move |s| s.bg(pressed))
            } else {
                thumb.border_color(clear)
            };
            let mut seg = div()
                .id(i)
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_selected(selected)
                // UI Automation's SelectionItem for a radio button comes from its toggled state, not aria-selected.
                .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                .test_support()
                .relative()
                .h_full()
                .px(px(if self.compact { 8. } else { 10. }))
                .flex()
                .items_center()
                .text_color(if selected { p.fg.hsla() } else { p.muted.hsla() })
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .child(thumb)
                .child(div().relative().child(option))
                .children(count.map(|n| {
                    div()
                        .relative()
                        .ml(Space::S1.px())
                        .min_w(count_width)
                        .text_center()
                        .font_family(Text::MonoSmall.family())
                        .font_weight(gpui_kit::FontWeight::NORMAL)
                        .text_size(px(Text::MonoSmall.size_px()))
                        .line_height(px(Text::MonoSmall.line_px()))
                        .text_color(intent.map_or(p.subtle, |i| p.intent(i)).hsla())
                        .child(n.to_string())
                }))
                .children(intent.filter(|_| count.is_none()).map(|intent| div().relative().ml(px(6.)).flex_none().size(px(6.)).bg(p.intent(intent).hsla())));
            // A hairline between two segments neither of which is the choice; beside the thumb it would only crowd it.
            if i > 0 && !selected && i != self.selected + 1 {
                seg = seg.child(div().absolute().left_0().top(px(7.)).bottom(px(7.)).w(px(1.)).bg(rim));
            }
            if !selected && let Some(handler) = handler {
                seg = seg.group(SEGMENT_GROUP).cursor_pointer().hover(move |s| s.text_color(p.fg.hsla())).on_click(move |_, w, cx| handler(i, w, cx));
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
            .border_color(rim)
            .bg(p.sunken.hsla())
            // A milled tray: the thumb is a key lifted out of it.
            .shadow(crate::elevation::recessed(cx))
            .overflow_hidden()
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .children(options)
            .control(fixed);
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
        let forced = crate::theme::forced_colors(cx);
        // A frosted pill: a wash of its colour under a firmer edge of the same colour; without an intent, the raised
        // surface under the pane rim. A contrast theme gets whole colours, no washes.
        let (bg, border, fg) = match self.intent {
            Some(i) => {
                let c = p.intent(i);
                (c.with_alpha(0.14).hsla(), if forced { c.hsla() } else { c.with_alpha(0.28).hsla() }, c.hsla())
            }
            None => (if forced { p.hover.hsla() } else { p.raised.with_alpha(0.75).hsla() }, crate::elevation::pane_rim(cx), p.muted.hsla()),
        };
        let (_, _, _, face) = Text::MonoSmall.metrics();
        div()
            .flex_none()
            .self_center()
            .h(px(19.))
            .flex()
            .items_center()
            .px(px(6.))
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(px(crate::tokens::Text::Overline.size_px()))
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
    icon: Option<Icon>,
    on_toggle: Option<ActionHandler>,
}

impl FilterChip {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, intent: Intent) -> Self {
        FilterChip { id: id.into(), text: text.into(), intent, active: false, enabled: true, faint: false, icon: None, on_toggle: None }
    }
    /// A glyph in the intent's colour in place of the square, so an error count and a warning count differ in shape too.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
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
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let faint = self.faint && !self.active;
        let color = if faint { p.subtle } else { p.intent(self.intent) };
        let (size, line, _, face) = Text::Body.metrics();
        // A toggle: off it is a quiet outline, on a wash of its colour with the text in it. The 1 px edge is always
        // there (it is also the focus ring), so switching never moves the count.
        let lit = can_toggle && ring(&focus, window);
        let accent = p.accent.hsla();
        let edge = move |c: gpui_kit::Hsla| if lit { accent } else { c };
        let (rest, hover, pressed, border, hover_border) = if self.active {
            let wash = |a: f32| color.with_alpha(a).hsla();
            (wash(0.14), wash(0.2), wash(0.26), gpui_kit::transparent_black(), gpui_kit::transparent_black())
        } else {
            (gpui_kit::transparent_black(), crate::primitives::whisper(cx), crate::button::pressed_fill(&p, dark).hsla(), p.border.hsla(), p.border_strong.hsla())
        };
        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.text.clone())
            .aria_toggled(if self.active { Toggled::True } else { Toggled::False })
            .test_support()
            .track_focus(&focus)
            .h(px(24.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(Radius::Xs.px())
            .border_1()
            .border_color(edge(border))
            .bg(rest)
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(if self.active { color.hsla() } else if faint { p.subtle.hsla() } else { p.fg.hsla() })
            .child(state_mark(self.icon, color.hsla()))
            .child(self.text);
        if !self.enabled {
            el = el.opacity(0.45);
        } else if let Some(handler) = self.on_toggle {
            let keyboard = handler.clone();
            let (hover_edge, pressed_edge) = (edge(hover_border), edge(hover_border));
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(hover).border_color(hover_edge))
                .active(move |s| s.bg(pressed).border_color(pressed_edge))
                .on_click(move |_, w, cx| handler(w, cx))
                .on_key_down(move |event, window, cx| {
                    if crate::focus::is_press(event, &["enter", "space"]) {
                        cx.stop_propagation();
                        keyboard(window, cx);
                    }
                });
        }
        el.control(!can_toggle)
    }
}

/// The mark before a state's words: its glyph, or a plain square.
pub(crate) fn state_mark(icon: Option<Icon>, color: gpui_kit::Hsla) -> gpui_kit::AnyElement {
    match icon {
        Some(icon) => div().flex_none().size(px(14.)).text_color(color).child(icon.small()).into_any_element(),
        None => div().flex_none().size(px(6.)).bg(color).into_any_element(),
    }
}

/// A live state with an action: "● Game running · Close".
#[derive(IntoElement)]
pub struct StatusPill {
    text: SharedString,
    intent: Intent,
    icon: Option<Icon>,
    action: Option<crate::button::Button>,
}

impl StatusPill {
    pub fn new(text: impl Into<SharedString>, intent: Intent) -> Self {
        StatusPill { text: text.into(), intent, icon: None, action: None }
    }
    /// What the state is, in place of the plain square.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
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
            .bg(color.with_alpha(0.14).hsla())
            .text_color(color.hsla())
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .child(state_mark(self.icon, color.hsla()))
            .child(self.text)
            .children(self.action)
    }
}

/// A keyboard shortcut, e.g. `Ctrl B`: one keycap. [`Kbd::chord`] draws a whole shortcut as a row of caps.
#[derive(IntoElement)]
pub struct Kbd {
    keys: SharedString,
    chord: bool,
}

impl Kbd {
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Kbd { keys: keys.into(), chord: false }
    }

    /// A whole shortcut, one cap per key: `Ctrl+Shift+P` is three caps 2 px apart, and a sequence (`Ctrl+K Ctrl+S`)
    /// puts a wider gap between its steps. `Ctrl++` is Ctrl and the plus key.
    pub fn chord(keys: impl Into<SharedString>) -> Self {
        Kbd { keys: keys.into(), chord: true }
    }
}

/// A shortcut's steps (split on spaces) and each step's keys (split on `+`, where an empty key is the plus key itself).
fn chord_steps(keys: &str) -> Vec<Vec<&str>> {
    keys.split_whitespace()
        .map(|step| {
            let mut out: Vec<&str> = Vec::new();
            let mut rest = step;
            while !rest.is_empty() {
                match rest.find('+') {
                    // A leading `+`, or one straight after a separator, is the plus key.
                    Some(0) => {
                        out.push("+");
                        rest = rest[1..].strip_prefix('+').unwrap_or(&rest[1..]);
                    }
                    Some(at) => {
                        out.push(&rest[..at]);
                        rest = &rest[at + 1..];
                    }
                    None => {
                        out.push(rest);
                        rest = "";
                    }
                }
            }
            out
        })
        .filter(|keys| !keys.is_empty())
        .collect()
}

/// One keycap: the raised fill, the pane rim, and the keycap's depth (a specular top edge and a 1 px lip along its foot,
/// so it stands on the surface like a key rather than a tag; nothing under a contrast theme). At least as wide as it is
/// tall.
fn keycap(keys: SharedString, cx: &App) -> gpui_kit::Div {
    let p = &Theme::get(cx).palette;
    let (_, _, _, face) = Text::MonoSmall.metrics();
    div()
        .flex_none()
        .self_center()
        .h(px(18.))
        .min_w(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .px(px(4.))
        .rounded(Radius::Xs.px())
        .border_1()
        .border_color(crate::elevation::pane_rim(cx))
        .bg(p.raised.hsla())
        .shadow(crate::elevation::keycap(cx))
        .text_color(p.muted.hsla())
        .text_size(px(crate::tokens::Text::Overline.size_px()))
        .line_height(px(14.))
        .font_family(face.family())
        .child(keys)
}

impl RenderOnce for Kbd {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !self.chord {
            return keycap(self.keys, cx).into_any_element();
        }
        let steps = chord_steps(&self.keys);
        let mut row = div().flex_none().self_center().flex().items_center().gap(px(6.));
        for keys in steps {
            row = row.child(div().flex().items_center().gap(px(2.)).children(keys.into_iter().map(|k| keycap(SharedString::from(k.to_owned()), cx))));
        }
        row.into_any_element()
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
        // Calm and roomy: the mark, then the title and its one sentence as a pair, then the action well clear of them.
        let words = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(Space::S2.px())
            .max_w(px(460.))
            .text_center()
            .child(crate::primitives::text(Text::Display, self.title.clone()))
            .children(self.message.map(|m| crate::primitives::text(Text::Subhead, m).fg(Fg::Muted)));
        div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title)
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(Space::S5.px())
            .p(Space::S6.px())
            .child(mark)
            .child(words)
            .children(self.action.map(|a| div().pt(Space::S1.px()).child(a)))
    }
}

#[cfg(test)]
mod tests {
    use super::{chord_steps, count_digits};

    #[test]
    fn counts_reserve_the_same_space_from_clean_to_fully_changed() {
        for total in [9, 76, 999, 1300] {
            assert_eq!(count_digits(&[total, 0, 0]), count_digits(&[total, total, 1]));
        }
        assert_eq!(count_digits(&[9]), count_digits(&[10]));
        assert_eq!(count_digits(&[0, 1300]), 4);
    }

    #[test]
    fn a_shortcut_splits_into_one_cap_per_key() {
        assert_eq!(chord_steps("Ctrl+Shift+P"), vec![vec!["Ctrl", "Shift", "P"]]);
        assert_eq!(chord_steps("F2"), vec![vec!["F2"]]);
        assert_eq!(chord_steps(""), Vec::<Vec<&str>>::new());
    }

    #[test]
    fn a_sequence_splits_into_steps() {
        assert_eq!(chord_steps("Ctrl+K  Ctrl+S"), vec![vec!["Ctrl", "K"], vec!["Ctrl", "S"]]);
    }

    #[test]
    fn the_plus_key_is_a_key() {
        assert_eq!(chord_steps("Ctrl++"), vec![vec!["Ctrl", "+"]]);
        assert_eq!(chord_steps("+"), vec![vec!["+"]]);
        assert_eq!(chord_steps("Ctrl+++B"), vec![vec!["Ctrl", "+", "B"]]);
    }
}
