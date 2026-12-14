//! `ScrubNumber`: the number field. Drag across it to scrub, click it to type.

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::actions::{SelectDown, SelectUp};
use gpui_kit::base::input::{Enter, Escape, MoveDown, MoveUp};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, CursorStyle, DispatchPhase, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    anchored, canvas, deferred, div, point, px,
};

use crate::textbox::{TextBox, Well, WellExt as _};
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::Theme;
use crate::tokens::{Radius, Text};

/// How far a step goes, from the modifiers held: Shift ×10, Alt ×0.1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrubSpeed {
    #[default]
    Normal,
    /// Shift: ten steps at a time.
    Coarse,
    /// Alt: a tenth of a step at a time (whole steps, more slowly, for integers).
    Fine,
}

impl ScrubSpeed {
    pub fn from_modifiers(modifiers: &Modifiers) -> Self {
        if modifiers.shift {
            ScrubSpeed::Coarse
        } else if modifiers.alt {
            ScrubSpeed::Fine
        } else {
            ScrubSpeed::Normal
        }
    }

    pub fn scale(self) -> f64 {
        match self {
            ScrubSpeed::Normal => 1.,
            ScrubSpeed::Coarse => 10.,
            ScrubSpeed::Fine => 0.1,
        }
    }
}

/// A scrub in progress: turns pointer movement into steps. Movement starts counting once the pointer has moved
/// [`Scrub::DEAD_ZONE`] px from the press (so a click stays a click), then every [`Scrub::PX_PER_STEP`] px is one step
/// at the current [`ScrubSpeed`]. Movement worth less than a step is carried to the next move, so a slow drag still
/// steps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scrub {
    press_x: Option<f32>,
    last_x: f32,
    dragging: bool,
    carry: f64,
    integer: bool,
}

impl Scrub {
    pub const DEAD_ZONE: f32 = 3.;
    pub const PX_PER_STEP: f32 = 4.;

    /// `integer`: fine (Alt) scrubbing moves whole steps, more slowly, instead of tenths.
    pub fn new(integer: bool) -> Self {
        Scrub { integer, ..Scrub::default() }
    }

    pub fn press(&mut self, x: f32) {
        *self = Scrub { press_x: Some(x), last_x: x, integer: self.integer, ..Scrub::default() };
    }

    pub fn is_pressed(&self) -> bool {
        self.press_x.is_some()
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// The pointer moved to `x`. Returns the steps to apply now, if any (negative is down).
    pub fn move_to(&mut self, x: f32, speed: ScrubSpeed) -> Option<f64> {
        let press = self.press_x?;
        if !self.dragging && (x - press).abs() < Self::DEAD_ZONE {
            return None;
        }
        self.dragging = true;
        let dx = x - self.last_x;
        self.last_x = x;
        self.carry += f64::from(dx / Self::PX_PER_STEP) * speed.scale();
        let quantum = if speed == ScrubSpeed::Fine && !self.integer { 0.1 } else { 1. };
        let whole = (self.carry / quantum).trunc() * quantum;
        if whole == 0. {
            return None;
        }
        self.carry -= whole;
        // Tenths are counted in floating point; give them back as the decimal they mean.
        Some((whole * 10.).round() / 10.)
    }

    /// The button went up. Returns whether that was a click (it never moved past the dead zone).
    pub fn release(&mut self) -> bool {
        let click = self.press_x.is_some() && !self.dragging;
        *self = Scrub::new(self.integer);
        click
    }
}

/// A ladder of fixed steps beside a number (Radiant's `SpinBoxLadder`): a column of rows, one per step (Radiant's are 1000, 100, 10, 1, .1, .01, 40 px each;
/// [`Ladder::rows`] keeps the ones the box can use). A middle-button press on a spin box opens it (the editors' event filters `0x14057C530` and `0x1409816F0`)
/// with its bottom edge at the pointer; the step is 1 until the pointer moves (`0x1409BE0C0`). On each move (`0x1409BE310`) the row under the pointer picks the
/// step; while the pointer is over the ladder nothing changes and the horizontal anchor follows it; off the ladder every [`Ladder::PX_PER_STEP`] px of
/// horizontal travel from the anchor adds one step (truncated toward zero), and the anchor moves on by the steps taken, so the remainder carries.
#[derive(Clone, Debug, PartialEq)]
pub struct Ladder {
    steps: Vec<f64>,
    anchor_x: f32,
    row: Option<usize>,
}

impl Ladder {
    /// Radiant's ladder.
    pub const RADIANT: [f64; 6] = [1000., 100., 10., 1., 0.1, 0.01];
    /// A row's height (Radiant's labels are at least 40 px, the form 94 x 240).
    pub const ROW: f32 = 40.;
    /// The ladder's width (`0x1409BE0C0` resizes it to 50 px).
    pub const WIDTH: f32 = 50.;
    /// Horizontal travel per step (`* 0.1` in Radiant's move handler).
    pub const PX_PER_STEP: f32 = 10.;

    /// A ladder opened with the pointer at `x`: no row is picked yet and the step is 1 (`0x1409BE0C0` sets it to `1.0f`).
    pub fn new(steps: Vec<f64>, x: f32) -> Self {
        Ladder { steps, anchor_x: x, row: None }
    }

    /// The rows Radiant shows for a box (`0x1409BE0C0`): an int box has no .1 and .01; a double box shows .01 from 2 decimals and .1 from 1; 1, 10, 100 and
    /// 1000 each need a maximum above them (`max` `None` is no maximum).
    pub fn rows(integer: bool, decimals: i32, max: Option<f64>) -> Vec<f64> {
        let above = |s: f64| max.is_none_or(|m| m > s);
        Self::RADIANT
            .iter()
            .copied()
            .filter(|s| match *s {
                x if x < 0.05 => !integer && decimals >= 2,
                x if x < 0.5 => !integer && decimals >= 1,
                x => above(x),
            })
            .collect()
    }

    pub fn steps(&self) -> &[f64] {
        &self.steps
    }

    /// The highlighted row, once the pointer has moved.
    pub fn row(&self) -> Option<usize> {
        self.row
    }

    pub fn step(&self) -> f64 {
        self.row.and_then(|r| self.steps.get(r)).copied().unwrap_or(1.)
    }

    /// The ladder's height.
    pub fn height(&self) -> f32 {
        Self::ROW * self.steps.len() as f32
    }

    /// The pointer moved to `x` (window), `y` from the ladder's top; `inside` when it is over the ladder. Returns the amount to add, if any: the row under `y`
    /// (the first whose bottom is below it, else the last) picks the step.
    pub fn move_to(&mut self, x: f32, y: f32, inside: bool) -> Option<f64> {
        let n = self.steps.len();
        if n == 0 {
            return None;
        }
        self.row = Some((0..n).find(|i| y < Self::ROW * (*i as f32 + 1.)).unwrap_or(n - 1));
        if inside {
            self.anchor_x = x;
            return None;
        }
        let whole = ((x - self.anchor_x) / Self::PX_PER_STEP).trunc();
        if whole == 0. {
            return None;
        }
        self.anchor_x += whole * Self::PX_PER_STEP;
        Some(f64::from(whole) * self.step())
    }
}

/// `value` (as the field shows it) plus `delta`, as the ladder writes it: an integer field truncates the sum toward zero (Radiant's `(int)` of the float sum),
/// the result stays within the limits, and a float is written without float noise. `None` when `value` is not a number.
pub fn ladder_value(value: &str, delta: f64, integer: bool, min: Option<f64>, max: Option<f64>) -> Option<String> {
    let v: f64 = value.replace(',', "").trim().parse().ok()?;
    let mut next = v + delta;
    if integer {
        next = next.trunc();
    }
    if let Some(hi) = max {
        next = next.min(hi);
    }
    if let Some(lo) = min {
        next = next.max(lo);
    }
    if integer {
        return Some(format!("{}", next as i64));
    }
    let rounded = (next * 1e9).round() / 1e9;
    Some(if rounded == 0. { "0".to_owned() } else { format!("{rounded}") })
}

/// What a [`ScrubNumber`] asks the app to do. It never changes its own value: the app applies these (stepping in
/// decimal, formatting, undo) and calls [`ScrubNumber::set_value`].
#[derive(Clone, Debug, PartialEq)]
pub enum ScrubEvent {
    /// Move by `steps` of the field's step (negative is down; 0.1 is a tenth of a step). `continuous` is true for
    /// scrub ticks and Ctrl+arrow steps, which undo merges into one step; false for a − or + click.
    Step { steps: f64, continuous: bool },
    /// The user typed a number and committed it (Enter, focus loss, or ↑/↓ before stepping). Exactly as typed,
    /// trimmed.
    Commit(SharedString),
    /// Typing was abandoned (Esc), the value is unchanged.
    Cancel,
}

/// The number field. It shows the value exactly as given (a GDT spells numbers its own way, so it is never
/// reformatted), scrubs on a horizontal drag and turns into a text box on a click.
///
/// Keys: Enter or F2 starts typing with everything selected; a digit, `-` or `.` starts typing with that character;
/// Ctrl+↑/↓ step (Shift ×10, Alt ×0.1). While typing: Enter commits, Esc cancels, ↑/↓ commit then step and keep
/// typing, focus loss commits. Plain ↑/↓ outside typing are left to the form (they walk its rows).
///
/// # Use when
/// A numeric property in the asset editor or the colour picker.
/// # Don't use when
/// The number is free text in a dialog (a port, a count you type once): use `TextField`.
/// # Example
/// ```ignore
/// let damage = cx.new(|cx| ScrubNumber::new("Damage", "10", window, cx));
/// cx.subscribe_in(&damage, window, |this, field, event: &ScrubEvent, window, cx| …);
/// ```
pub struct ScrubNumber {
    label: SharedString,
    value: SharedString,
    range: Option<SharedString>,
    disabled: Option<SharedString>,
    focus: FocusHandle,
    input: gpui_kit::Entity<TextInput>,
    typing: bool,
    invalid: bool,
    /// After ↑/↓ while typing: the next value set is the stepped one, shown in the still-open editor.
    reopen: bool,
    scrub: Scrub,
    width: Pixels,
    inherited: bool,
    /// A comma list typed in is committed as typed rather than refused (a part of a value in parts fills its siblings).
    list_paste: bool,
    /// The field's limits: the − or + that would pass one is dimmed and inert.
    min: Option<f64>,
    max: Option<f64>,
    /// The ladder's steps, when the field has one (`set_ladder`); the middle button opens it.
    ladder_steps: Option<Vec<f64>>,
    /// The open ladder: its state, its top-left in the window, and the value it has written so far.
    ladder: Option<(Ladder, gpui_kit::Point<Pixels>, SharedString)>,
    integer: bool,
    /// Drawn as a boxed well at rest instead of the quiet property-row look (`set_boxed`).
    boxed: bool,
    /// The pointer is over the field: its steppers show, as they do while the pointer is anywhere on its row.
    hovered: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ScrubEvent> for ScrubNumber {}

impl Focusable for ScrubNumber {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.typing { self.input.read(cx).focus_handle(cx) } else { self.focus.clone() }
    }
}

const NOT_A_NUMBER: &str = "Not a number. Enter a number, or press Esc to keep the old value.";
/// A − or + cell's width.
const STEP_CELL: f32 = 24.;

/// Whether `value` (as the record spells it) is at or past `limit` going `down` or up. No limit, or a value that
/// isn't a number, is never at a limit.
fn at_limit(value: &str, limit: Option<f64>, down: bool) -> bool {
    let (Some(limit), Ok(v)) = (limit, value.replace(',', "").trim().parse::<f64>()) else { return false };
    if down { v <= limit } else { v >= limit }
}

/// Where `value` (as the record spells it) sits between `min` and `max`, 0 to 1, clamped. `None` without both limits,
/// with limits that span nothing, or for a value that isn't a finite number.
fn fill_share(value: &str, min: Option<f64>, max: Option<f64>) -> Option<f32> {
    let (lo, hi) = (min?, max?);
    let v = value.replace(',', "").trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
    (hi > lo).then(|| ((v - lo) / (hi - lo)).clamp(0., 1.) as f32)
}

const HINT: &str ="Drag to scrub (Shift ×10, Alt ×0.1) · click to type · Ctrl+↑↓ step";

impl ScrubNumber {
    /// `label` is the field's accessible name (the property's label).
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let label = label.into();
        let input = cx.new(|cx| TextInput::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this: &mut Self, _, event: &TextInputEvent, window, cx| match event {
            // Leaving commits; text that isn't a number is dropped rather than left open behind the user.
            TextInputEvent::Blur if this.typing && !this.end_typing(true, window, cx) => {
                this.end_typing(false, window, cx);
                cx.emit(ScrubEvent::Cancel);
            }
            TextInputEvent::Change => {
                this.reopen = false;
                if this.invalid {
                    this.invalid = false;
                    cx.notify();
                }
            }
            _ => {}
        });
        ScrubNumber {
            label,
            value: value.into(),
            range: None,
            disabled: None,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            input,
            typing: false,
            invalid: false,
            reopen: false,
            scrub: Scrub::new(false),
            width: px(0.),
            inherited: false,
            list_paste: false,
            min: None,
            max: None,
            ladder_steps: None,
            ladder: None,
            integer: false,
            boxed: false,
            hovered: false,
            _subscriptions: vec![subscription],
        }
    }

    /// The value as the record spells it. A value changed underneath an open editor drops the typing (the user was
    /// editing something that is no longer there), except the step that ↑/↓ asked for, which the editor shows.
    pub fn set_value(&mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let value = value.into();
        if self.typing && self.reopen {
            // Both answers to ↑/↓ land here (the commit, then the step); typing again ends it.
            self.value = value.clone();
            self.input.update(cx, |input, cx| {
                input.set_value(value, window, cx);
                input.select_all(window, cx);
            });
        } else if value != self.value {
            if self.typing {
                self.typing = false;
                self.invalid = false;
                if self.input.read(cx).focus_handle(cx).is_focused(window) {
                    self.focus.focus(window, cx);
                }
            }
            self.value = value;
        }
        cx.notify();
    }

    /// A value set by assistive technology (UI Automation SetValue): committed as a typed number would be, so the
    /// app's undo and validation see no difference. Text that isn't a number, an unchanged value and a disabled field
    /// are ignored.
    fn set_value_from_assistive_tech(&mut self, text: &str, _window: &mut Window, cx: &mut Context<Self>) {
        let text = text.trim();
        if self.disabled.is_some() || text.is_empty() || text == self.value.as_ref() {
            return;
        }
        if is_number(text) || (self.list_paste && text.contains(',')) {
            cx.emit(ScrubEvent::Commit(SharedString::from(text.to_owned())));
        }
    }

    pub fn value(&self) -> &SharedString {
        &self.value
    }

    /// The value comes from the asset's parent chain, not the asset: it's drawn quietly (subtle text) so the asset's
    /// own values stand out.
    pub fn set_inherited(&mut self, inherited: bool, cx: &mut Context<Self>) {
        if self.inherited != inherited {
            self.inherited = inherited;
            cx.notify();
        }
    }

    /// With this on, typed text with a comma that isn't a number is committed as typed (the app reads it as a list)
    /// instead of keeping the editor open.
    pub fn set_list_paste(&mut self, on: bool) {
        self.list_paste = on;
    }

    /// The field's limits. At the minimum the − button dims and stops responding, at the maximum the +. The app still
    /// clamps what it applies; this only tells the buttons.
    pub fn set_bounds(&mut self, min: Option<f64>, max: Option<f64>, cx: &mut Context<Self>) {
        if (self.min, self.max) != (min, max) {
            (self.min, self.max) = (min, max);
            cx.notify();
        }
    }

    /// Draws the field boxed at rest: the full well, its hairline and its − + always showing. Off (the default) it is
    /// quiet in a property row, the value on a whisper of a recess, and the well, its edge and its − + come up while
    /// the pointer is on the row or the field, or the field has focus. Turn it on for a field that sits outside a
    /// `PropertyRow`.
    pub fn set_boxed(&mut self, boxed: bool, cx: &mut Context<Self>) {
        if self.boxed != boxed {
            self.boxed = boxed;
            cx.notify();
        }
    }

    /// Integers scrub in whole steps even with Alt.
    pub fn set_integer(&mut self, integer: bool) {
        self.scrub = Scrub::new(integer);
        self.integer = integer;
    }

    /// Gives the field a [`Ladder`] of these steps (`Ladder::RADIANT` for Radiant's): hold the middle button on the field and drag sideways off the ladder;
    /// each change is a [`ScrubEvent::Commit`] of the new value. `None` takes it away.
    pub fn set_ladder(&mut self, steps: Option<Vec<f64>>) {
        self.ladder_steps = steps;
    }

    /// Whether the ladder is open.
    pub fn is_laddering(&self) -> bool {
        self.ladder.is_some()
    }

    /// The ladder as it draws while open, `row` picked: for the gallery, which can't hold a middle button down.
    pub(crate) fn ladder_preview(steps: &[f64], row: Option<usize>, cx: &App) -> gpui_kit::Div {
        ladder_pill(steps, row, cx)
    }

    fn ladder_press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(steps) = self.ladder_steps.clone() else { return };
        if self.disabled.is_some() || self.typing {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.focus.focus(window, cx);
        let ladder = Ladder::new(steps, f32::from(event.position.x));
        // `0x14057C530`: the ladder's bottom edge at the pointer, its left edge at the pointer's x, never above the top (Radiant keeps it 100 px below
        // the screen's top; here the window's).
        let top = (event.position.y - px(ladder.height())).max(px(0.));
        self.ladder = Some((ladder, point(event.position.x, top), self.value.clone()));
        cx.notify();
    }

    fn ladder_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (integer, min, max) = (self.integer, self.min, self.max);
        let Some((ladder, origin, value)) = self.ladder.as_mut() else { return };
        let x = f32::from(event.position.x - origin.x);
        let y = f32::from(event.position.y - origin.y);
        let inside = (0. ..Ladder::WIDTH).contains(&x) && (0. ..ladder.height()).contains(&y);
        let row = ladder.row();
        let delta = ladder.move_to(f32::from(event.position.x), y, inside);
        let changed_row = row != ladder.row();
        if let Some(next) = delta.and_then(|d| ladder_value(value, d, integer, min, max)) {
            if next != value.as_ref() {
                *value = next.clone().into();
                cx.emit(ScrubEvent::Commit(next.into()));
            }
            cx.notify();
        } else if changed_row {
            cx.notify();
        }
    }

    fn ladder_release(&mut self, cx: &mut Context<Self>) {
        if self.ladder.take().is_some() {
            cx.notify();
        }
    }

    fn render_ladder(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let (ladder, origin, _) = self.ladder.as_ref()?;
        Some(deferred(anchored().position(*origin).child(ladder_pill(ladder.steps(), ladder.row(), cx))).with_priority(1).into_any_element())
    }

    /// The range, for the tooltip's second line ("Range 0 – 100"), already formatted by the app.
    pub fn set_range(&mut self, range: Option<SharedString>, cx: &mut Context<Self>) {
        self.range = range;
        cx.notify();
    }

    /// Disables the field; the reason is its tooltip. `None` enables it.
    pub fn set_disabled(&mut self, reason: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        if reason.is_some() && self.typing {
            self.end_typing(false, window, cx);
        }
        self.disabled = reason;
        cx.notify();
    }

    pub fn is_typing(&self) -> bool {
        self.typing
    }

    /// What is typed so far, when typing is open and differs from the value (a commit that has not happened yet).
    pub fn typed_text(&self, cx: &App) -> Option<String> {
        if !self.typing {
            return None;
        }
        let text = self.input.read(cx).value().trim().to_string();
        (!text.is_empty() && text != self.value.as_ref()).then_some(text)
    }

    /// Ctrl+Z with typing open throws the typing away instead of undoing history. Returns whether there was any.
    pub fn discard_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.typing {
            return false;
        }
        self.end_typing(false, window, cx);
        self.focus.focus(window, cx);
        true
    }

    /// Ends typing as Enter would, for an app that acts on the field's value now: a dialog's OK pressed while the box still has the caret. The number
    /// typed comes back for the app to apply itself (a [`ScrubEvent::Commit`] reaches subscribers only after the current update, after the OK has read
    /// the old value), and no event is sent. Nothing typed, or the value retyped, is `Ok(None)` and closes the editor. Text that isn't a number keeps
    /// the editor open and marked as Enter does, and is `Err` with the field's message.
    pub fn commit_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<SharedString>, SharedString> {
        if !self.typing {
            return Ok(None);
        }
        let text = self.input.read(cx).value().trim().to_string();
        let changed = !text.is_empty() && text != self.value.as_ref();
        if changed && !is_number(&text) && !(self.list_paste && text.contains(',')) {
            self.invalid = true;
            cx.notify();
            return Err(NOT_A_NUMBER.into());
        }
        let caret_here = self.input.read(cx).focus_handle(cx).is_focused(window);
        self.typing = false;
        self.invalid = false;
        self.reopen = false;
        if caret_here {
            // the box keeps the focus the closed editor had, as Esc leaves it
            self.focus.focus(window, cx);
        }
        cx.notify();
        Ok(changed.then(|| SharedString::from(text)))
    }

    /// Opens the text box: with the value selected, or with `first` typed in its place.
    pub(crate) fn begin_typing(&mut self, first: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled.is_some() {
            return;
        }
        self.typing = true;
        self.invalid = false;
        let text = SharedString::from(first.map(str::to_string).unwrap_or_else(|| self.value.to_string()));
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            if first.is_none() {
                input.select_all(window, cx);
            }
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Closes the text box, committing when asked. Text that isn't a number keeps it open (returns false): dropping
    /// it silently would lose what was typed.
    fn end_typing(&mut self, commit: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.typing {
            return true;
        }
        let text = self.input.read(cx).value().trim().to_string();
        if commit && !text.is_empty() && text != self.value.as_ref() {
            if !is_number(&text) && !(self.list_paste && text.contains(',')) {
                self.invalid = true;
                cx.notify();
                return false;
            }
            cx.emit(ScrubEvent::Commit(text.into()));
        }
        self.typing = false;
        self.invalid = false;
        self.reopen = false;
        let _ = window;
        cx.notify();
        true
    }

    fn step(&mut self, steps: f64, continuous: bool, cx: &mut Context<Self>) {
        if self.disabled.is_none() && steps != 0. {
            cx.emit(ScrubEvent::Step { steps, continuous });
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled.is_some() {
            return;
        }
        let k = &event.keystroke;
        let m = &k.modifiers;
        match k.key.as_str() {
            "up" | "down" if m.control && !m.platform => {
                let speed = ScrubSpeed::from_modifiers(m).scale();
                self.step(if k.key == "up" { speed } else { -speed }, true, cx);
            }
            "enter" | "f2" if !m.modified() => self.begin_typing(None, window, cx),
            _ if !m.control && !m.alt && !m.platform => {
                // A digit, "-" or "." starts typing with it, like a spreadsheet cell.
                let typed = k.key_char.as_deref().unwrap_or(k.key.as_str());
                if typed.len() == 1 && typed.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '.') {
                    let typed = typed.to_string();
                    self.begin_typing(Some(&typed), window, cx);
                } else {
                    return;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled.is_some() || self.typing {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.focus.focus(window, cx);
        self.scrub.press(f32::from(event.position.x));
        cx.notify();
    }

    fn scrub_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(steps) = self.scrub.move_to(f32::from(event.position.x), ScrubSpeed::from_modifiers(&event.modifiers)) {
            self.step(steps, true, cx);
        }
    }

    fn scrub_release(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.scrub.release() {
            self.begin_typing(None, window, cx);
        }
        cx.notify();
    }

    /// − or +: one step (Shift ×10, Alt ×0.1). Not a tab stop, and it acts on press: the keyboard stays on the field.
    ///
    /// Each button is a cell of its own, 24 px wide with a divider on the side facing the value, a hover fill and a
    /// darker fill while pressed. `enabled` is false at the field's limit: the button dims, shows the plain cursor and
    /// ignores the press.
    ///
    /// `shown`: the cell is drawn (boxed, hovered, focused or scrubbing); otherwise it keeps its room and its
    /// accessibility node and shows while the pointer is on the property row.
    ///
    /// `leads`: the cell sits before the value (a boxed field's −), so its divider is on its right; every other cell
    /// trails the value and has it on its left.
    #[allow(clippy::too_many_arguments, reason = "one private call site per cell; a struct would only rename the arguments")]
    fn step_button(
        id: &'static str,
        icon: Icon,
        label: &'static str,
        direction: f64,
        enabled: bool,
        shown: bool,
        leads: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette;
        let cell = div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .test_support()
            .flex_none()
            .w(px(STEP_CELL))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            // The divider comes up with the icon; the cell itself is always there.
            .border_color(if shown { p.border.hsla() } else { p.border.hsla().alpha(0.) })
            .when(!shown, |d| d.group_hover(super::ROW_GROUP, move |s| s.border_color(p.border.hsla())))
            .child(crate::textbox::reveal(icon.xsmall(), shown));
        let cell = if leads { cell.border_r_1() } else { cell.border_l_1() };
        if !enabled {
            return cell.text_color(p.border_strong.hsla()).cursor_default().into_any_element();
        }
        cell.cursor_pointer()
            .text_color(p.muted.hsla())
            .hover(move |s| s.bg(p.hover.hsla()).text_color(p.fg.hsla()))
            .active(move |s| s.bg(p.border_strong.hsla()).text_color(p.fg.hsla()))
            // It answers a mouse press; the empty click handler lets UI Automation Invoke it.
            .on_click(|_, _, _| {})
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    let speed = ScrubSpeed::from_modifiers(&event.modifiers).scale();
                    this.step(direction * speed, false, cx);
                }),
            )
            .into_any_element()
    }

    /// The thin accent bar along the bottom edge while a scrub or the ladder is moving the value: with both limits set
    /// it fills to the value's place between them, else it runs the field's width. It overlays the field, so nothing
    /// moves.
    fn scrub_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette;
        let share = self.fill_share().unwrap_or(1.);
        // Inset from the rounded corners (GPUI clips to the rectangle, not the radius).
        div()
            .absolute()
            .left(px(2.))
            .right(px(2.))
            .bottom(px(0.))
            .h(px(2.))
            .child(div().h_full().w(gpui_kit::relative(share)).bg(p.accent.hsla()))
    }

    /// The value's place between the field's limits, 0 to 1 (the ladder's value while it is open). `None` for a field
    /// without both limits or a value that isn't a number: there is nothing to fill against.
    fn fill_share(&self) -> Option<f32> {
        let value = self.ladder.as_ref().map_or(&self.value, |(_, _, value)| value);
        fill_share(value.as_ref(), self.min, self.max)
    }

    /// The proportional fill of a bounded field: a tint of the accent from the left edge to the value's place between
    /// the limits, behind the value and the − +. Calm at rest, brighter under the pointer, with focus or while the
    /// value is moving. It takes no pointer events and no room.
    fn fill_bar(share: f32, lit: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette;
        // Inset a pixel from the well's edge, with its own radius (GPUI clips to the rectangle, not the radius).
        div()
            .absolute()
            .top(px(1.))
            .bottom(px(1.))
            .left(px(1.))
            .right(px(1.))
            .rounded(Radius::Xs.px())
            .overflow_hidden()
            .child(div().h_full().w(gpui_kit::relative(share)).bg(p.accent.with_alpha(if lit { 0.20 } else { 0.11 }).hsla()))
    }

    /// Whether the value is at the minimum (`down`) or maximum (`!down`), so that button has nowhere to go.
    fn at_limit(&self, down: bool) -> bool {
        at_limit(self.value.as_ref(), if down { self.min } else { self.max }, down)
    }

    fn render_typing(&mut self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let p = Theme::get(cx).palette;
        let mut input = super::mono_input(TextBox::new(&self.input).aria_label(self.label.clone()), super::field_height());
        if self.invalid {
            input = input.focus_bordered(false).border_color(p.danger.hsla());
        }
        let mut wrap = div()
            .id(self.label.clone())
            .w_full()
            .on_action(cx.listener(|this, _: &Enter, window, cx| {
                if this.end_typing(true, window, cx) {
                    this.focus.focus(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.end_typing(false, window, cx);
                this.focus.focus(window, cx);
                cx.emit(ScrubEvent::Cancel);
            }))
            .on_action(cx.listener(|this, _: &MoveUp, window, cx| this.commit_and_step(1., window, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, window, cx| this.commit_and_step(-1., window, cx)))
            // Shift+↑/↓ (×10) arrive as selection moves, which a one-line box doesn't use.
            .on_action(cx.listener(|this, _: &SelectUp, window, cx| this.commit_and_step(10., window, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, window, cx| this.commit_and_step(-10., window, cx)))
            // Alt+↑/↓ (×0.1) have no binding in the box at all.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                if k.modifiers.alt && !k.modifiers.control && (k.key == "up" || k.key == "down") {
                    cx.stop_propagation();
                    this.commit_and_step(if k.key == "up" { 0.1 } else { -0.1 }, window, cx);
                }
            }))
            .child(input);
        if self.invalid {
            wrap = wrap.tooltip(super::tip(NOT_A_NUMBER));
        }
        wrap.into_any_element()
    }

    /// ↑/↓ while typing: commit what was typed, step `steps` from it, and keep typing on the stepped value. (The
    /// steps come from the key: a synthetic keystroke doesn't move the window's modifier state.)
    fn commit_and_step(&mut self, steps: f64, window: &mut Window, cx: &mut Context<Self>) {
        if !self.end_typing(true, window, cx) {
            return;
        }
        self.step(steps, true, cx);
        // Still typing: the app's answer (set_value) refills the box.
        self.typing = true;
        self.reopen = true;
        self.input.update(cx, |input, cx| input.select_all(window, cx));
    }
}

/// Whether `text` reads as a number: invariant culture, an optional sign, digits with an optional fraction and
/// exponent, thousands written `1,234,567.5`.
pub(crate) fn is_number(text: &str) -> bool {
    let text = text.trim();
    let digits: String = if thousands(text) { text.replace(',', "") } else { text.to_string() };
    !digits.is_empty() && digits.parse::<f64>().is_ok_and(f64::is_finite) && !digits.contains(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
}

/// A ladder step as its row reads: `1000`, `10`, `1`, `.1`, `.01`.
fn step_label(step: f64) -> SharedString {
    let text = format!("{step}");
    if step >= 1. { text.into() } else { text.trim_start_matches('0').to_owned().into() }
}

/// The ladder as an instrument: a pill on the floating plane, one row per step in tabular mono, the row under the
/// pointer in the accent. Its outer size is the ladder's geometry exactly ([`Ladder::WIDTH`] by [`Ladder::ROW`] a
/// row, plus its 1 px rim as before), which the pointer's hit test relies on.
pub(crate) fn ladder_pill(steps: &[f64], row: Option<usize>, cx: &App) -> gpui_kit::Div {
    use crate::elevation::{Elevate as _, Elevation};
    let p = Theme::get(cx).palette;
    let (size, line, _, face) = Text::MonoSmall.metrics();
    let last = steps.len().saturating_sub(1);
    let rows = steps.iter().enumerate().map(|(i, step)| {
        let on = Some(i) == row;
        // The highlight sits inside the row, clear of the pill's rounded corners.
        let mark = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(Radius::Xs.px())
            .when(on, |d| d.bg(p.accent.hsla()).text_color(p.on_accent.hsla()).font_weight(gpui_kit::FontWeight::SEMIBOLD))
            .child(step_label(*step));
        div()
            .h(px(Ladder::ROW))
            .w_full()
            .flex_none()
            .p(px(3.))
            .when(i < last, |d| d.border_b_1().border_color(p.border.hsla()))
            .child(mark)
    });
    div()
        .w(px(Ladder::WIDTH))
        .elevated(Elevation::Popover, cx)
        .flex()
        .flex_col()
        .text_size(size)
        .line_height(line)
        .font_family(face.family())
        .text_color(p.fg.hsla())
        .children(rows)
}

/// `^[+-]?\d{1,3}(,\d{3})+(\.\d+)?$`
fn thousands(text: &str) -> bool {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = match body.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (body, None),
    };
    let mut groups = whole.split(',');
    let first_ok = groups.next().is_some_and(|g| (1..=3).contains(&g.len()) && g.chars().all(|c| c.is_ascii_digit()));
    let rest: Vec<&str> = groups.collect();
    first_ok
        && !rest.is_empty()
        && rest.iter().all(|g| g.len() == 3 && g.chars().all(|c| c.is_ascii_digit()))
        && fraction.is_none_or(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_digit()))
}

impl Render for ScrubNumber {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.typing {
            return self.render_typing(cx);
        }
        let p = Theme::get(cx).palette;
        let enabled = self.disabled.is_none();
        let focus = self.focus.clone().tab_stop(enabled);
        let (size, line, _, face) = Text::Mono.metrics();
        let show_steps = enabled && f32::from(self.width) >= super::BUTTONS_MIN_WIDTH;
        let tooltip: SharedString = match (&self.disabled, &self.range) {
            (Some(reason), _) => reason.clone(),
            (None, Some(range)) => format!("{HINT}\n{range}").into(),
            (None, None) => HINT.into(),
        };
        let entity = cx.entity();
        let scrubbing = self.scrub.is_pressed();
        let focused = enabled && self.focus.is_focused(window);
        let ring = focused && window.last_input_was_keyboard();
        let shown = self.boxed || self.hovered || focused || scrubbing || self.ladder.is_some();
        let well = Well { ghost: !self.boxed, ring, live: enabled, dim: false };
        // Only draw the proportional range fill while actively scrubbing or using the value ladder: at rest a partial
        // tinted bar inside a numeric box reads like a stray selection rather than a range.
        let active_scrub = self.scrub.is_dragging() || self.ladder.is_some();
        let fill = if crate::theme::forced_colors(cx) || !active_scrub {
            None
        } else {
            self.fill_share().filter(|&s| s > 0.)
        };
        let lit = active_scrub;
        let mut field = div()
            .id(self.label.clone())
            .role(Role::SpinButton)
            .aria_label(self.label.clone())
            .aria_value(self.value.clone())
            .when(enabled, |d| {
                // UI Automation's Value.SetValue / RangeValue.SetValue (AP-PROP-10): the same commit as typing it in.
                let entity = entity.clone();
                d.on_a11y_action(gpui_kit::AccessibleAction::SetValue, move |data, window, cx| {
                    let text = match data {
                        Some(gpui_kit::accesskit::ActionData::Value(text)) => text.to_string(),
                        Some(gpui_kit::accesskit::ActionData::NumericValue(n)) => n.to_string(),
                        _ => return,
                    };
                    entity.update(cx, |this, cx| this.set_value_from_assistive_tech(&text, window, cx));
                })
            })
            .test_support()
            .when(enabled, |d| d.track_focus(&focus))
            .relative()
            .w_full()
            .h(super::field_height())
            .flex()
            .items_center()
            .overflow_hidden()
            .well(well, cx)
            .focus_visible(move |s| s.border_color(p.accent.hsla()))
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(if self.inherited { p.subtle.hsla() } else { p.fg.hsla() })
            .tooltip(super::tip(tooltip))
            .on_prepaint({
                let entity = entity.clone();
                move |bounds, _, cx| {
                    entity.update(cx, |this, cx| {
                        if this.width != bounds.size.width {
                            this.width = bounds.size.width;
                            cx.notify();
                        }
                    })
                }
            })
            // The fill goes in first, so the value, the − + and the scrub bar all draw over it.
            .children(fill.map(|share| Self::fill_bar(share, lit, cx)))
            // Boxed, − and + flank the value, as a spin box's do. Quiet in a property row, both trail it: the value
            // starts at the field's left edge, in one column with the text, path and reference values around it.
            .children((show_steps && self.boxed).then(|| Self::step_button("step-down", Icon::Minus, "Step down", -1., !self.at_limit(true), shown, true, cx)))
            .child(div().flex_1().min_w_0().px(px(8.)).truncate().child(self.value.clone()))
            .children((show_steps && !self.boxed).then(|| Self::step_button("step-down", Icon::Minus, "Step down", -1., !self.at_limit(true), shown, false, cx)))
            .children(show_steps.then(|| Self::step_button("step-up", Icon::Plus, "Step up", 1., !self.at_limit(false), shown, false, cx)))
            .children((self.scrub.is_dragging() || self.ladder.is_some()).then(|| self.scrub_bar(cx)));
        if enabled {
            field = field
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if this.hovered != *hovered {
                        this.hovered = *hovered;
                        cx.notify();
                    }
                }))
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
                // A quick click can go down and up within one frame, before the window-wide release listener below
                // exists; the field's own release catches it.
                .on_mouse_up(MouseButton::Left, cx.listener(Self::scrub_release))
                .on_mouse_down(MouseButton::Middle, cx.listener(Self::ladder_press))
                .on_key_down(cx.listener(Self::key_down));
        } else {
            field = field.opacity(0.45);
        }
        if scrubbing {
            // While the button is down the whole window is the scrub surface: the pointer may leave the field.
            field = field.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        window.set_window_cursor_style(CursorStyle::ResizeLeftRight);
                        let moved = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                moved.update(cx, |this, cx| this.scrub_move(event, cx));
                            }
                        });
                        let released = entity.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                                released.update(cx, |this, cx| this.scrub_release(event, window, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        if self.ladder.is_some() {
            // The ladder follows the pointer anywhere in the window until the middle button comes up.
            let (moved, released) = (cx.entity(), cx.entity());
            field = field.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moved = moved.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                moved.update(cx, |this, cx| this.ladder_move(event, cx));
                            }
                        });
                        let released = released.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture && event.button == MouseButton::Middle {
                                released.update(cx, |this, cx| this.ladder_release(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        let ladder = self.render_ladder(cx);
        div().w_full().child(field).children(ladder).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_steps_by_the_row_under_the_pointer_every_ten_px_off_the_ladder() {
        // Radiant's SpinBoxLadder move handler (0x1409BE310): row by y, anchor follows the pointer over the ladder, (dx * 0.1) truncated steps off it.
        let mut l = Ladder::new(Ladder::RADIANT.to_vec(), 100.);
        assert_eq!((l.step(), l.row()), (1., None), "0x1409BE0C0: step 1 and no row until the pointer moves");
        assert_eq!(Ladder::rows(true, 0, Some(255.)), [100., 10., 1.], "an int box up to 255: no 1000, no tenths");
        assert_eq!(Ladder::rows(false, 1, Some(1.)), [0.1], "max 1 hides the 1 row; one decimal hides .01");
        assert_eq!(Ladder::rows(false, 2, None), Ladder::RADIANT);
        assert_eq!(l.move_to(140., 130., true), None, "over the ladder: no change, the anchor follows");
        assert_eq!(l.move_to(149., 130., false), None);
        assert_eq!(l.move_to(165., 130., false), Some(2.));
        assert_eq!(l.move_to(169., 130., false), None, "the remainder carries: 9 px past the new anchor");
        assert_eq!(l.move_to(171., 10., false), Some(1000.), "row 0 is 1000");
        assert_eq!(l.move_to(150., 999., false), Some(-0.02), "below the last row: the last step");
        assert_eq!(ladder_value("5", 2.7, true, None, Some(6.)).as_deref(), Some("6"));
        assert_eq!(ladder_value("5", -0.5, true, None, None).as_deref(), Some("4"));
        assert_eq!(ladder_value("0.1", 0.2, false, None, None).as_deref(), Some("0.3"));
        assert_eq!(ladder_value("1,000", 1.0, false, Some(0.), None).as_deref(), Some("1001"));
        assert_eq!(ladder_value("x", 1.0, false, None, None), None);
    }

    #[test]
    fn a_click_inside_the_dead_zone_stays_a_click() {
        let mut s = Scrub::new(false);
        s.press(100.);
        assert_eq!(s.move_to(102., ScrubSpeed::Normal), None);
        assert_eq!(s.move_to(98., ScrubSpeed::Normal), None);
        assert!(s.release());
    }

    #[test]
    fn a_step_button_is_inert_at_the_limit_it_would_pass() {
        assert!(super::at_limit("0", Some(0.), true));
        assert!(!super::at_limit("0", Some(1.), false));
        assert!(super::at_limit("1,000", Some(1000.), false));
        assert!(!super::at_limit("0.3", Some(1.), false));
        assert!(!super::at_limit("abc", Some(0.), true));
        assert!(!super::at_limit("5", None, true));
    }

    #[test]
    fn the_fill_is_the_values_share_of_a_bounded_range_clamped() {
        assert_eq!(super::fill_share("50", Some(0.), Some(100.)), Some(0.5));
        assert_eq!(super::fill_share(" 1,000 ", Some(0.), Some(4000.)), Some(0.25));
        assert_eq!(super::fill_share("-5", Some(0.), Some(100.)), Some(0.));
        assert_eq!(super::fill_share("250", Some(0.), Some(100.)), Some(1.));
        assert_eq!(super::fill_share("50", None, Some(100.)), None, "no minimum");
        assert_eq!(super::fill_share("50", Some(0.), None), None, "no maximum");
        assert_eq!(super::fill_share("50", Some(10.), Some(10.)), None, "limits that span nothing");
        assert_eq!(super::fill_share("abc", Some(0.), Some(100.)), None);
        assert_eq!(super::fill_share("nan", Some(0.), Some(100.)), None);
    }

    #[test]
    fn four_px_per_step_with_the_remainder_carried() {
        let mut s = Scrub::new(false);
        s.press(100.);
        // Past the dead zone the whole distance from the press counts: 5 px is one step, 1 px carried.
        assert_eq!(s.move_to(105., ScrubSpeed::Normal), Some(1.));
        assert_eq!(s.move_to(107., ScrubSpeed::Normal), None);
        assert_eq!(s.move_to(108., ScrubSpeed::Normal), Some(1.));
        assert_eq!(s.move_to(92., ScrubSpeed::Normal), Some(-4.));
        assert!(!s.release());
    }

    #[test]
    fn shift_is_ten_and_alt_a_tenth() {
        let mut s = Scrub::new(false);
        s.press(0.);
        assert_eq!(s.move_to(8., ScrubSpeed::Coarse), Some(20.));
        assert_eq!(s.move_to(12., ScrubSpeed::Fine), Some(0.1));
        assert_eq!(s.move_to(24., ScrubSpeed::Fine), Some(0.3));
    }

    #[test]
    fn fine_integers_step_whole_but_slower() {
        let mut s = Scrub::new(true);
        s.press(0.);
        assert_eq!(s.move_to(20., ScrubSpeed::Fine), None);
        assert_eq!(s.move_to(40., ScrubSpeed::Fine), Some(1.));
    }

    /// A dialog's OK takes what is still typed: `commit_typing` hands the number back at once and sends no event (a `Commit` would arrive after the OK
    /// had read the old value). Breaks if: the typed number is lost, the editor stays open after a good number, text that isn't a number closes the
    /// editor or reaches the app, or the call sends an event as well.
    #[gpui_kit::test]
    fn commit_typing_hands_back_the_typed_number_now_and_keeps_bad_text_open(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| ScrubNumber::new("R", "10", window, cx));
        let field = window.root(cx).expect("root");
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = heard.clone();
        let _sub = cx.update(|cx| cx.subscribe(&field, move |_, e: &ScrubEvent, _| log.borrow_mut().push(e.clone())));
        window
            .update(cx, |n, window, cx| {
                assert_eq!(n.commit_typing(window, cx), Ok(None), "not typing: nothing to take");
                n.begin_typing(Some("128"), window, cx);
                assert_eq!(n.commit_typing(window, cx), Ok(Some("128".into())));
                assert!(!n.is_typing(), "a number closes the editor");
                n.begin_typing(Some("12x"), window, cx);
                assert_eq!(n.commit_typing(window, cx), Err(NOT_A_NUMBER.into()));
                assert!(n.is_typing() && n.invalid, "text that isn't a number stays open and marked, as Enter leaves it");
                n.discard_typing(window, cx);
                n.begin_typing(None, window, cx);
                assert_eq!(n.commit_typing(window, cx), Ok(None), "the value itself, untouched, is nothing to take");
                assert!(!n.is_typing());
            })
            .expect("window");
        cx.run_until_parked();
        assert!(heard.borrow().is_empty(), "the caller applies the number; no event as well: {:?}", heard.borrow());
    }

    #[test]
    fn numbers_read_invariant_with_thousands() {
        for ok in ["0", "-1.5", ".5", "1e3", "+2", "1,234", "-12,345,678.25"] {
            assert!(is_number(ok), "{ok}");
        }
        for bad in ["", "abc", "1,23", "1.2.3", "1,2345", "nan", "inf", "1,234.", "--1"] {
            assert!(!is_number(bad), "{bad}");
        }
    }
}
