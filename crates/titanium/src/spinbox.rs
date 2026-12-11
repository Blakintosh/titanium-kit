//! `SpinBox`: a typed decimal with up and down arrows (Qt's `QDoubleSpinBox`). The value rules are [`SpinRules`], pure
//! and tested; the entity only wires them to a text box, the arrows, the keys and the wheel.

use std::rc::Rc;

use gpui_kit::base::input::{Enter, Escape, MoveDown, MovePageDown, MovePageUp, MoveUp};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Render, Role, ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window, div, px,
};

use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::textbox::TextBox;
use crate::theme::Theme;

/// What a page key is worth, in steps (Qt: PageUp/PageDown move ten steps).
pub const PAGE_STEPS: f64 = 10.;

/// The value rules of a spin box: its range, step and decimals. Every value that leaves a rule is rounded to the
/// decimals and within the range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinRules {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub decimals: u32,
}

impl SpinRules {
    /// A range given backwards is put right way round.
    pub fn new(min: f64, max: f64, step: f64, decimals: u32) -> Self {
        SpinRules { min: min.min(max), max: min.max(max), step, decimals }
    }

    /// `v` to the decimals (halves away from zero).
    pub fn round(&self, v: f64) -> f64 {
        let scale = 10f64.powi(self.decimals.min(15) as i32);
        (v * scale).round() / scale
    }

    /// `v` rounded, then within the range. Not a number is the minimum.
    pub fn normalize(&self, v: f64) -> f64 {
        if v.is_nan() { self.min } else { self.round(v).clamp(self.min, self.max) }
    }

    /// The number `text` spells (invariant culture, spaces around it ignored), or `None` when it isn't one.
    pub fn parse(&self, text: &str) -> Option<f64> {
        text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
    }

    /// What typing `text` commits: its number normalized, or `last` unchanged when `text` doesn't parse.
    pub fn commit(&self, text: &str, last: f64) -> f64 {
        self.parse(text).map_or(last, |v| self.normalize(v))
    }

    /// `value` moved `steps` steps (negative is down), normalized. A page key is [`PAGE_STEPS`] steps.
    pub fn step_by(&self, value: f64, steps: f64) -> f64 {
        self.normalize(value + steps * self.step)
    }

    /// The value as the box shows it: always `decimals` places.
    pub fn format(&self, value: f64) -> String {
        format!("{:.*}", self.decimals as usize, value)
    }
}

type Handler = Rc<dyn Fn(f64, &mut Window, &mut App)>;

/// What a spin box tells its owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpinEvent {
    /// The value changed through typing, an arrow, a key or the wheel.
    Changed(f64),
    /// The box took the keyboard focus (a click, Tab or a programmatic focus): a dialog whose radio belongs to the box checks it.
    Focused,
}

/// A decimal in a typed box with arrows. Enter or leaving the box commits typing; text that isn't a number puts the
/// last value back; the value clamps and rounds. Up/Down and the arrows step by `step`, PageUp/PageDown by ten steps,
/// the wheel by one while the pointer is over it.
///
/// # Use when
/// A plain decimal with a known range that is typed as often as it is nudged (a playback rate).
/// # Don't use when
/// A property row's value: use `ScrubNumber`. A choice of feel over exactness: use `Slider`.
/// # Example
/// ```ignore
/// cx.new(|cx| SpinBox::new("Playback rate", window, cx).range(0.01, 5.).step(0.1).decimals(2).value(1.)
///     .on_change(|v, _, _| set_rate(v)))
/// ```
pub struct SpinBox {
    label: SharedString,
    rules: SpinRules,
    value: f64,
    input: Entity<TextInput>,
    on_change: Option<Handler>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SpinEvent> for SpinBox {}

impl SpinBox {
    /// `label` is the box's accessible name. Starts at 0 in the range 0 to 100, step 1, no decimals.
    pub fn new(label: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| {
            match event {
                TextInputEvent::Blur => this.commit_typed(window, cx),
                TextInputEvent::Focus => cx.emit(SpinEvent::Focused),
                _ => {}
            }
        });
        SpinBox {
            label: label.into(),
            rules: SpinRules::new(0., 100., 1., 0),
            value: 0.,
            input,
            on_change: None,
            _subscriptions: vec![subscription],
        }
    }

    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.rules = SpinRules::new(min, max, self.rules.step, self.rules.decimals);
        self.value = self.rules.normalize(self.value);
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.rules.step = step;
        self
    }

    pub fn decimals(mut self, decimals: u32) -> Self {
        self.rules.decimals = decimals;
        self.value = self.rules.normalize(self.value);
        self
    }

    /// The starting value, normalized. Set the range and decimals first.
    pub fn value(mut self, value: f64) -> Self {
        self.value = self.rules.normalize(value);
        self
    }

    /// Called with the new value whenever the user changes it (not when the app sets it).
    pub fn on_change(mut self, handler: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn rules(&self) -> SpinRules {
        self.rules
    }

    pub fn current(&self) -> f64 {
        self.value
    }

    /// The app sets the value (normalized); no change is reported.
    pub fn set_value(&mut self, value: f64, cx: &mut Context<Self>) {
        self.value = self.rules.normalize(value);
        cx.notify();
    }

    fn apply(&mut self, next: f64, window: &mut Window, cx: &mut Context<Self>) {
        let changed = next != self.value;
        self.value = next;
        self.show(window, cx);
        if changed {
            cx.emit(SpinEvent::Changed(next));
            if let Some(handler) = self.on_change.clone() {
                handler(next, window, cx);
            }
            cx.notify();
        }
    }

    /// Writes the value into the text box as it is spelled.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = SharedString::from(self.rules.format(self.value));
        self.input.update(cx, |input, cx| {
            if input.value().as_ref() != text.as_ref() {
                input.set_value(text, window, cx);
            }
        });
    }

    /// Commits what is typed in the box as leaving it or Enter would (parsed, rounded, clamped; text that isn't a number
    /// keeps the last value), reports a change like any other, and returns the value. An owner whose OK button is
    /// clicked while the box still has focus calls this first, so it reads what the user sees.
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f64 {
        let text = self.input.read(cx).value().to_string();
        let next = self.rules.commit(&text, self.value);
        self.apply(next, window, cx);
        self.value
    }

    fn commit_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
    }

    /// Commits any typing, then moves `steps` steps.
    fn step_by(&mut self, steps: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_typed(window, cx);
        let next = self.rules.step_by(self.value, steps);
        self.apply(next, window, cx);
    }

    fn arrow(id: &'static str, icon: Icon, label: &'static str, direction: f64, enabled: bool, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let p = Theme::get(cx).palette;
        // The cells fill the box's right edge, so their hover fill follows its rounded corner (GPUI clips to the
        // rectangle, not the radius).
        let inner = crate::tokens::Radius::Sm.px() - px(1.);
        let cell = div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .test_support()
            .w(px(18.))
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .when(direction > 0., |d| d.rounded_tr(inner))
            .when(direction < 0., |d| d.rounded_br(inner))
            .child(icon.xsmall());
        if !enabled {
            return cell.text_color(p.border_strong.hsla()).cursor_default().into_any_element();
        }
        cell.cursor_pointer()
            .text_color(p.muted.hsla())
            .hover(move |s| s.bg(p.hover.hsla()).text_color(p.fg.hsla()))
            .active(move |s| s.bg(p.border_strong.hsla()).text_color(p.fg.hsla()))
            // The empty click lets UI Automation Invoke it; the press does the work and leaves the keyboard on the box.
            .on_click(|_, _, _| {})
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.step_by(direction, window, cx);
                }),
            )
            .into_any_element()
    }
}

impl Render for SpinBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Not while typing: the box keeps what the user is editing until it commits.
        if !self.input.read(cx).focus_handle(cx).contains_focused(window, cx) {
            self.show(window, cx);
        }
        // In the box's trailing slot: flush with its edge behind a hairline, and out of the text's press handling.
        let arrows = div()
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .child(Self::arrow("spin-up", Icon::ChevronUp, "Increase", 1., self.value < self.rules.max, cx))
            .child(Self::arrow("spin-down", Icon::ChevronDown, "Decrease", -1., self.value > self.rules.min, cx));
        let input = crate::props::mono_input(TextBox::new(&self.input).aria_label(self.label.clone()), crate::props::field_height())
            .trailing(arrows);
        div()
            .id(self.label.clone())
            .role(Role::SpinButton)
            .aria_label(self.label.clone())
            .aria_value(SharedString::from(self.rules.format(self.value)))
            .test_support()
            .w_full()
            .on_action(cx.listener(|this, _: &Enter, window, cx| this.commit_typed(window, cx)))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.show(window, cx);
                this.input.update(cx, |input, cx| input.select_all(window, cx));
            }))
            .on_action(cx.listener(|this, _: &MoveUp, window, cx| this.step_by(1., window, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, window, cx| this.step_by(-1., window, cx)))
            .on_action(cx.listener(|this, _: &MovePageUp, window, cx| this.step_by(PAGE_STEPS, window, cx)))
            .on_action(cx.listener(|this, _: &MovePageDown, window, cx| this.step_by(-PAGE_STEPS, window, cx)))
            // The wheel steps while hovered, up for up; the box takes it so a scroller around it stays put.
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let dy = f32::from(event.delta.pixel_delta(px(20.)).y);
                if dy != 0. {
                    cx.stop_propagation();
                    this.step_by(if dy > 0. { 1. } else { -1. }, window, cx);
                }
            }))
            .child(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Radiant's Animation pane playback rate.
    fn rate() -> SpinRules {
        SpinRules::new(0.01, 5., 0.1, 2)
    }

    #[test]
    fn typing_parses_clamps_and_rounds() {
        let r = rate();
        assert_eq!(r.commit("2.5", 1.), 2.5);
        assert_eq!(r.commit(" 0.333 ", 1.), 0.33);
        assert_eq!(r.commit("0.337", 1.), 0.34);
        assert_eq!(r.commit("99", 1.), 5.);
        assert_eq!(r.commit("-3", 1.), 0.01);
        assert_eq!(r.commit("0", 1.), 0.01);
    }

    #[test]
    fn text_that_does_not_parse_reverts_to_the_last_value() {
        let r = rate();
        for bad in ["", "abc", "1.2.3", "nan", "inf", "--1", "1,5"] {
            assert_eq!(r.commit(bad, 1.7), 1.7, "{bad:?}");
        }
    }

    #[test]
    fn arrows_step_by_step_and_stay_in_range() {
        let r = rate();
        assert_eq!(r.step_by(1., 1.), 1.1);
        assert_eq!(r.step_by(0.3, 1.), 0.4, "no float noise: 0.3 + 0.1");
        assert_eq!(r.step_by(1., -1.), 0.9);
        assert_eq!(r.step_by(4.95, 1.), 5.);
        assert_eq!(r.step_by(5., 1.), 5.);
        assert_eq!(r.step_by(0.05, -1.), 0.01);
        assert_eq!(r.step_by(0.01, -1.), 0.01);
    }

    #[test]
    fn page_keys_step_ten_times_as_far() {
        let r = rate();
        assert_eq!(r.step_by(1., PAGE_STEPS), 2.);
        assert_eq!(r.step_by(1., -PAGE_STEPS), 0.01);
        assert_eq!(r.step_by(4.5, PAGE_STEPS), 5.);
    }

    #[test]
    fn the_box_shows_every_decimal() {
        let r = rate();
        assert_eq!(r.format(1.), "1.00");
        assert_eq!(r.format(0.01), "0.01");
        assert_eq!(SpinRules::new(0., 10., 1., 0).format(3.), "3");
    }

    #[test]
    fn a_backwards_range_is_put_right_and_nan_is_the_minimum() {
        let r = SpinRules::new(5., 0.01, 0.1, 2);
        assert_eq!((r.min, r.max), (0.01, 5.));
        assert_eq!(r.normalize(f64::NAN), 0.01);
        assert_eq!(r.normalize(f64::INFINITY), 5.);
    }
}
