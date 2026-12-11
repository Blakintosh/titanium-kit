//! `ChoiceField`: one of a fixed set of options, picked from a drop-down.

use std::time::{Duration, Instant};

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};

use super::popup::{self, LINE, LINES, ListScroll};
use crate::icon::Icon;
use crate::theme::Theme;
use crate::tokens::{Radius, Text, Width};

/// One option: the value stored, and the label shown when it differs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceOption {
    pub value: SharedString,
    pub label: SharedString,
}

impl ChoiceOption {
    /// An option shown as its value (data, drawn in mono).
    pub fn new(value: impl Into<SharedString>) -> Self {
        let value = value.into();
        ChoiceOption { label: value.clone(), value }
    }

    /// An option with a label of its own (prose, drawn in the UI face).
    pub fn labelled(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        ChoiceOption { value: value.into(), label: label.into() }
    }

    fn is_data(&self) -> bool {
        self.label == self.value
    }
}

/// The user picked an option (by index). Only the user's actions emit it: a key, a click in the list, type-ahead.
/// Nothing the app sets, and no wheel over the closed field, ever does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceEvent {
    Pick(usize),
}

/// A drop-down of options. Closed, ↑/↓ pick the previous or next option straight away and typing picks by the
/// start of a label; Alt+↓ or F4 (or a click) open the list. Open, ↑/↓, Page Up/Down, Home and End move the
/// highlight, Enter or a click picks it, and Esc, Alt+↑ or F4 close without picking. The wheel over the closed field
/// scrolls the page, never the value.
///
/// # Use when
/// A property with a fixed set of options (a deffile's combo).
/// # Don't use when
/// The user may type a value that isn't listed: use `RefField` (asset names). Two or three options always visible:
/// use `Segmented`.
/// # Example
/// ```ignore
/// let class = cx.new(|cx| ChoiceField::new("Weapon class", options, Some(2), window, cx));
/// ```
pub struct ChoiceField {
    label: SharedString,
    options: Vec<ChoiceOption>,
    selected: Option<usize>,
    unlisted: SharedString,
    open: bool,
    highlight: Option<usize>,
    scroll: ListScroll,
    typed: String,
    typed_at: Option<Instant>,
    disabled: Option<SharedString>,
    inherited: bool,
    focus: FocusHandle,
    bounds: Bounds<Pixels>,
    /// Drawn as a raised control at rest instead of the quiet property-row look (`set_boxed`).
    boxed: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ChoiceEvent> for ChoiceField {}

impl Focusable for ChoiceField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// How long typed letters keep building one prefix.
const TYPE_AHEAD: Duration = Duration::from_millis(1000);
/// The narrowest a quiet field gets: room for a short value and its chevron, and a target worth aiming at.
const QUIET_MIN_WIDTH: f32 = 96.;
/// The narrowest the open list gets, whatever the field's width.
const LIST_MIN_WIDTH: f32 = 180.;
/// What a list row adds around its label: the check column (14) and its gap (6), the row's padding (8 + 8), its
/// margin (4 + 4), and the card's rim (1 + 1).
const LIST_ROW_CHROME: f32 = 14. + 6. + 16. + 8. + 2.;

impl ChoiceField {
    pub fn new(
        label: impl Into<SharedString>,
        options: Vec<ChoiceOption>,
        selected: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let subscriptions = vec![
            cx.on_blur(&focus, window, |this: &mut Self, _, cx| this.close(cx)),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if !window.is_window_active() {
                    this.close(cx);
                }
            }),
        ];
        ChoiceField {
            label: label.into(),
            options,
            selected,
            unlisted: SharedString::default(),
            open: false,
            highlight: None,
            scroll: ListScroll::default(),
            typed: String::new(),
            typed_at: None,
            disabled: None,
            inherited: false,
            focus,
            bounds: Bounds::default(),
            boxed: false,
            _subscriptions: subscriptions,
        }
    }

    /// The value comes from the asset's parent chain, not the asset: it's drawn quietly (subtle text) so the asset's
    /// own values stand out.
    pub fn set_inherited(&mut self, inherited: bool, cx: &mut Context<Self>) {
        if self.inherited != inherited {
            self.inherited = inherited;
            cx.notify();
        }
    }

    /// Draws the field as a raised control at rest (a fill, a hairline, the control's edge) across its slot's full
    /// width, as a drop-down in a dialog reads. Off (the default) it is quiet in a property row: the value and its
    /// chevron in a faint resting container that fits the value (96 px at least, never wider than the slot, where a
    /// long value truncates), with the control coming up while the pointer is on the row or the field, the list is
    /// open or it has focus. Turn it on for a field that sits outside a `PropertyRow`.
    pub fn set_boxed(&mut self, boxed: bool, cx: &mut Context<Self>) {
        if self.boxed != boxed {
            self.boxed = boxed;
            cx.notify();
        }
    }

    pub fn set_options(&mut self, options: Vec<ChoiceOption>, selected: Option<usize>, cx: &mut Context<Self>) {
        self.options = options;
        self.selected = selected.filter(|i| *i < self.options.len());
        self.close(cx);
    }

    /// The current option. Setting it never emits [`ChoiceEvent`].
    pub fn set_selected(&mut self, selected: Option<usize>, cx: &mut Context<Self>) {
        self.selected = selected.filter(|i| *i < self.options.len());
        cx.notify();
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// What the field shows when no option is selected: a stored value the options don't list ("custom: x").
    pub fn set_unlisted(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.unlisted = text.into();
        cx.notify();
    }

    pub fn set_disabled(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        self.disabled = reason;
        self.close(cx);
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        if self.disabled.is_some() || self.options.is_empty() {
            return;
        }
        self.open = true;
        self.highlight = self.selected;
        self.scroll = ListScroll::default();
        if let Some(i) = self.selected {
            self.scroll.centre(i, self.options.len());
        }
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.notify();
        }
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.options.len() {
            self.selected = Some(index);
            cx.emit(ChoiceEvent::Pick(index));
        }
        self.close(cx);
        cx.notify();
    }

    fn move_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        let len = self.options.len();
        if len == 0 {
            return;
        }
        let next = match self.highlight {
            Some(i) => i.saturating_add_signed(by).min(len - 1),
            None if by > 0 => (by as usize - 1).min(len - 1),
            None => 0,
        };
        self.highlight = Some(next);
        self.scroll.reveal(next, len);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.disabled.is_some() {
            return;
        }
        let k = &event.keystroke;
        let m = &k.modifiers;
        let len = self.options.len();
        let page = (LINES - 1) as isize;
        if self.open {
            match (k.key.as_str(), m.alt) {
                ("down", false) => self.move_highlight(1, cx),
                ("up", false) => self.move_highlight(-1, cx),
                ("pagedown", _) => self.move_highlight(page, cx),
                ("pageup", _) => self.move_highlight(-page, cx),
                ("home", _) => self.move_highlight(-(len as isize), cx),
                ("end", _) => self.move_highlight(len as isize, cx),
                ("enter", _) | ("space", _) => match self.highlight {
                    Some(i) => self.pick(i, cx),
                    None => self.close(cx),
                },
                ("escape", _) | ("f4", _) | ("up" | "down", true) => self.close(cx),
                ("tab", _) => {
                    self.close(cx);
                    return;
                }
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        match (k.key.as_str(), m.alt) {
            ("down", true) | ("f4", false) => self.open(cx),
            ("down", false) if !m.modified() => self.pick(self.selected.map_or(0, |i| (i + 1).min(len.saturating_sub(1))), cx),
            ("up", false) if !m.modified() => self.pick(self.selected.map_or(0, |i| i.saturating_sub(1)), cx),
            ("home", false) if !m.modified() && len > 0 => self.pick(0, cx),
            ("end", false) if !m.modified() && len > 0 => self.pick(len - 1, cx),
            _ if !m.control && !m.alt && !m.platform => {
                let Some(ch) = k.key_char.as_deref().and_then(|s| s.chars().next()).filter(|c| !c.is_control() && *c != ' ') else {
                    return;
                };
                let now = Instant::now();
                if self.typed_at.is_none_or(|at| now.duration_since(at) > TYPE_AHEAD) {
                    self.typed.clear();
                }
                self.typed_at = Some(now);
                self.typed.extend(ch.to_lowercase());
                let labels: Vec<&str> = self.options.iter().map(|o| o.label.as_ref()).collect();
                if let Some(i) = find_typed(&labels, self.selected, &self.typed) {
                    self.pick(i, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn press(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled.is_some() {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.focus.focus(window, cx);
        if self.open { self.close(cx) } else { self.open(cx) }
    }

    /// The width the open list needs for its longest label, in the face each option is drawn in.
    fn list_fit(&self, window: &Window) -> Pixels {
        let widest = self
            .options
            .iter()
            .map(|option| {
                let style = if option.is_data() { Text::Mono } else { Text::Body };
                let (size, _, weight, face) = style.metrics();
                let mut font = gpui_kit::font(face.family());
                font.weight = weight;
                let run = gpui_kit::TextRun {
                    len: option.label.len(),
                    font,
                    color: gpui_kit::Hsla::default(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                f32::from(window.text_system().layout_line(&option.label, size, &[run], None).width)
            })
            .fold(0., f32::max);
        px((widest + LIST_ROW_CHROME).ceil())
    }

    fn render_list(&mut self, fit: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette;
        let len = self.options.len();
        let (range, offset) = self.scroll.visible(len);
        let rows = range
            .map(|i| {
                let option = &self.options[i];
                let highlighted = self.highlight == Some(i);
                let mut row = div()
                    .id(("option", i))
                    .role(Role::ListBoxOption)
                    .aria_label(option.label.clone())
                    .aria_selected(self.selected == Some(i))
                    .test_support()
                    .h(px(LINE))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .mx(px(4.))
                    .rounded(Radius::Xs.px())
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(14.))
                            .flex_none()
                            .text_color(p.accent.hsla())
                            .children((self.selected == Some(i)).then(|| Icon::Check.xsmall())),
                    )
                    .child(div().truncate().child(option.label.clone()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.pick(i, cx);
                        }),
                    );
                if option.is_data() {
                    row = row.font_family(Text::Mono.family());
                }
                row = if highlighted { row.bg(p.accent.with_alpha(0.18).hsla()) } else { row.hover(move |s| s.bg(p.hover.hsla())) };
                row.into_any_element()
            })
            .collect();
        // At least the field, at least `LIST_MIN_WIDTH`, and as wide as the longest option (to a picker's width): a
        // tight trigger in a row still opens a list that can be read.
        let width = self.bounds.size.width.max(px(LIST_MIN_WIDTH)).max(fit.min(px(Width::Picker430.px())));
        popup::card(cx)
            .id("choice-list")
            .role(Role::ListBox)
            .aria_label(self.label.clone())
            .test_support()
            .w(width)
            .text_color(p.fg.hsla())
            .on_scroll(cx.listener(move |this, event, _, cx| {
                this.scroll.wheel(popup::wheel_lines(event), len);
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // A press on the field itself toggles it; anything else outside closes the list.
                if !this.bounds.contains(&event.position) {
                    this.close(cx);
                }
            }))
            .child(popup::window(rows, offset, len))
    }
}

/// The option a typed prefix picks: the next one after `current` whose label starts with it. Typing one letter
/// over and over walks the options starting with that letter.
fn find_typed(labels: &[&str], current: Option<usize>, typed: &str) -> Option<usize> {
    let len = labels.len();
    let mut chars = typed.chars();
    let first = chars.next()?;
    let repeating = chars.all(|c| c == first);
    let prefix: String = if repeating { first.to_string() } else { typed.to_string() };
    // A growing prefix may still match the current option; a repeated letter moves on.
    let start = match current {
        Some(i) if repeating => i + 1,
        Some(i) => i,
        None => 0,
    };
    (0..len).map(|n| (start + n) % len).find(|&i| labels[i].to_lowercase().starts_with(&prefix))
}

impl Render for ChoiceField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let enabled = self.disabled.is_none();
        // A choice is a control that opens a list, so it is raised like a button, not recessed like a well: the
        // wells in a form take typing, this takes a click. Quiet at rest in a row; up while open or focused.
        let forced = crate::theme::forced_colors(cx);
        let focused = enabled && self.focus.is_focused(window);
        let ring = focused && window.last_input_was_keyboard();
        let up = self.boxed || self.open || focused || forced;
        // At rest in a row it still has a container (a faint fill inside a gossamer rim), so the chevron belongs to
        // something instead of floating in empty space. `up` covers forced colours, which take the plain control.
        let (rest_bg, rest_edge) = if up {
            (p.raised.hsla(), p.border.hsla())
        } else if Theme::get(cx).id.is_dark() {
            (p.sunken.with_alpha(0.55).hsla(), crate::elevation::pane_rim(cx))
        } else {
            (p.raised.with_alpha(0.80).hsla(), crate::elevation::pane_rim(cx))
        };
        let edge = if self.open || ring { p.accent.hsla() } else { rest_edge };
        let focus = self.focus.clone().tab_stop(enabled);
        let shown = self.selected.and_then(|i| self.options.get(i));
        let mono = shown.is_none_or(ChoiceOption::is_data);
        let text = shown.map(|o| o.label.clone()).unwrap_or_else(|| self.unlisted.clone());
        let (size, line, _, face) = if mono { Text::Mono.metrics() } else { Text::Body.metrics() };
        let entity = cx.entity();
        let mut field = div()
            .id("choice")
            .role(Role::ComboBox)
            .aria_label(self.label.clone())
            .aria_value(text.clone())
            .aria_expanded(self.open)
            .when(enabled, |d| {
                // UI Automation's Value.SetValue (AP-PROP-10): the option whose value or label is the text is picked.
                let entity = entity.clone();
                d.on_a11y_action(gpui_kit::AccessibleAction::SetValue, move |data, _, cx| {
                    let Some(gpui_kit::accesskit::ActionData::Value(text)) = data else { return };
                    let text = text.trim().to_owned();
                    entity.update(cx, |this, cx| {
                        let at = this.options.iter().position(|o| o.value.as_ref() == text).or_else(|| {
                            this.options.iter().position(|o| o.label.as_ref().eq_ignore_ascii_case(&text))
                        });
                        if let Some(i) = at.filter(|&i| this.selected != Some(i)) {
                            this.pick(i, cx);
                        }
                    });
                })
            })
            .test_support()
            .track_focus(&focus)
            .relative()
            .h(super::field_height())
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(8.))
            .pr(px(6.))
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(edge)
            .focus_visible(move |s| s.border_color(p.accent.hsla()))
            .bg(rest_bg)
            .when(up && !forced, |d| d.shadow(crate::elevation::control(cx)))
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(if self.inherited { p.subtle.hsla() } else { p.fg.hsla() })
            .on_prepaint(move |bounds, _, cx| {
                entity.update(cx, |this, _| this.bounds = bounds);
            })
            // The value takes the field's room (a boxed field's width, a quiet one's minimum) and gives it back first.
            .child(div().flex_grow(1.).flex_shrink(1.).min_w_0().truncate().child(text))
            // The chevron is part of the control at rest (muted, inside the resting container) and firms up to the
            // text colour while the pointer is on the row or the list is open.
            .child(
                div()
                    .flex_none()
                    .text_color(if self.open { p.fg.hsla() } else { p.muted.hsla() })
                    .group_hover(super::ROW_GROUP, move |s| s.text_color(p.fg.hsla()))
                    .child(Icon::ChevronDown.xsmall()),
            );
        if let Some(reason) = self.disabled.clone() {
            field = field.opacity(0.45).tooltip(super::tip(reason));
        } else {
            let (raised, quiet, strong, hover) = (p.raised.hsla(), p.border.hsla(), p.border_strong.hsla(), p.hover.hsla());
            let keep_edge = self.open || ring;
            field = field
                .cursor_pointer()
                .hover(move |s| {
                    let s = s.bg(hover);
                    if keep_edge { s } else { s.border_color(strong) }
                })
                .when(!up, |d| {
                    // The row lifts the resting container to the full control: its fill, its hairline and its edge.
                    let wear = if forced { Vec::new() } else { crate::elevation::control(cx) };
                    d.group_hover(super::ROW_GROUP, move |s| s.bg(raised).border_color(quiet).shadow(wear.clone()))
                })
                .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
                .on_key_down(cx.listener(Self::key_down));
        }
        if self.open {
            let fit = self.list_fit(window);
            field = field.child(popup::below(self.render_list(fit, cx)));
        }
        if self.boxed {
            return field.w_full().into_any_element();
        }
        // Quiet in a row, the field fits its value: the chevron sits by the label instead of at the far end of the
        // value column. It never gets narrower than a short value needs, nor wider than the slot, where a long value
        // truncates.
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .child(field.flex_initial().min_w(px(QUIET_MIN_WIDTH)).max_w_full())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::find_typed;

    const LABELS: [&str; 5] = ["Pistol", "Rifle", "Rocket launcher", "Shotgun", "SMG"];

    #[test]
    fn a_prefix_picks_the_first_match_from_the_current_option() {
        assert_eq!(find_typed(&LABELS, None, "r"), Some(1));
        assert_eq!(find_typed(&LABELS, Some(1), "ro"), Some(2));
        assert_eq!(find_typed(&LABELS, Some(0), "sm"), Some(4));
        assert_eq!(find_typed(&LABELS, Some(0), "x"), None);
    }

    #[test]
    fn repeating_a_letter_walks_its_options_and_wraps() {
        assert_eq!(find_typed(&LABELS, Some(1), "r"), Some(2));
        assert_eq!(find_typed(&LABELS, Some(2), "rr"), Some(1));
        assert_eq!(find_typed(&LABELS, Some(3), "s"), Some(4));
        assert_eq!(find_typed(&LABELS, Some(4), "ss"), Some(3));
    }
}
