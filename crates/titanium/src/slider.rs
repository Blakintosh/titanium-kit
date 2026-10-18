//! A horizontal slider over a range of numbers (GPUI Kit's, with Titanium's states): the value follows the app, and
//! the app hears each move and the release.

use std::cell::RefCell;
use std::rc::Rc;

use crate::focus::FocusRing as _;
use gpui_kit::component::slider::{Slider as KitSlider, SliderEvent, SliderState};
use gpui_kit::{
    App, AppContext as _, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div,
};

/// What the user did to a slider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderChange {
    /// A press or a drag moved it to this value (the first one of a gesture is the press).
    Moved(f32),
    /// The press ended here.
    Released(f32),
}

type Handler = Rc<dyn Fn(SliderChange, &mut Window, &mut App)>;

struct Kept {
    state: Entity<SliderState>,
    range: (f32, f32, f32),
    handler: Rc<RefCell<Option<Handler>>>,
    _events: Subscription,
}

/// A slider from `min` to `max` in steps of `step`.
///
/// # Use when
/// Picking a number by feel within a known range (a frame, a field of view).
/// # Don't use when
/// The exact number matters more than the feel: use `ScrubNumber`.
/// # Example
/// ```ignore
/// Slider::new("fov", "Field of view", 65., 120., 1., fov).on_change(|c, w, cx| …)
/// ```
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    label: SharedString,
    range: (f32, f32, f32),
    value: f32,
    disabled: bool,
    large: Option<f32>,
    on_change: Option<Handler>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, min: f32, max: f32, step: f32, value: f32) -> Self {
        Slider { id: id.into(), label: label.into(), range: (min, max.max(min), step), value, disabled: false, large: None, on_change: None }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What PageUp and PageDown move it by (the arrows move it by one step); without it they are not used.
    pub fn large_step(mut self, large: f32) -> Self {
        self.large = Some(large);
        self
    }

    pub fn on_change(mut self, handler: impl Fn(SliderChange, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

fn make(range: (f32, f32, f32), value: f32, handler: &Rc<RefCell<Option<Handler>>>, window: &mut Window, cx: &mut App) -> (Entity<SliderState>, Subscription) {
    let state = cx.new(|_| SliderState::new().min(range.0).max(range.1).step(range.2).default_value(value));
    let handler = handler.clone();
    let events = window.subscribe(&state, cx, move |_, event: &SliderEvent, window, cx| {
        let change = match event {
            SliderEvent::Change(v) => SliderChange::Moved(v.start()),
            SliderEvent::Release(v) => SliderChange::Released(v.start()),
        };
        let h = handler.borrow().clone();
        if let Some(h) = h {
            h(change, window, cx);
        }
    });
    (state, events)
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let range = self.range;
        let value = self.value.clamp(range.0, range.1);
        let kept = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let handler: Rc<RefCell<Option<Handler>>> = Rc::new(RefCell::new(None));
            let (state, events) = make(range, value, &handler, window, cx);
            Kept { state, range, handler, _events: events }
        });
        // The range changed (another clip): a new state, as Kit's range is fixed at creation.
        if kept.read(cx).range != range {
            let handler = kept.read(cx).handler.clone();
            let (state, events) = make(range, value, &handler, window, cx);
            kept.update(cx, |k, _| {
                k.state = state;
                k.range = range;
                k._events = events;
            });
        }
        *kept.read(cx).handler.borrow_mut() = self.on_change.clone();
        let state = kept.read(cx).state.clone();
        if (state.read(cx).value().start() - value).abs() > f32::EPSILON {
            state.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        crate::chase_hints::element(&self.id, None, Some(self.disabled));
        // The keyboard: the arrows move it a step, PageUp and PageDown a large step, Home and End to the ends.
        let focus = crate::focus::handle(&self.id, self.large.is_some() && !self.disabled, window, cx);
        let (keys_state, keys_handler, large, disabled) = (state.clone(), self.on_change.clone(), self.large, self.disabled);
        div()
            .id(self.id)
            .track_focus(&focus)
            .focus_ring(cx)
            .on_key_down(move |event, window, cx| {
                if disabled || large.is_none() || event.keystroke.modifiers.modified() {
                    return;
                }
                let (min, max, step) = range;
                let now = keys_state.read(cx).value().start();
                let to = match event.keystroke.key.as_str() {
                    "left" | "down" => now - step,
                    "right" | "up" => now + step,
                    "pagedown" => now - large.unwrap_or(step),
                    "pageup" => now + large.unwrap_or(step),
                    "home" => min,
                    "end" => max,
                    _ => return,
                }
                .clamp(min, max);
                cx.stop_propagation();
                if (to - now).abs() <= f32::EPSILON {
                    return;
                }
                keys_state.update(cx, |s, cx| s.set_value(to, window, cx));
                if let Some(h) = keys_handler.clone() {
                    h(SliderChange::Moved(to), window, cx);
                    h(SliderChange::Released(to), window, cx);
                }
            })
            .role(Role::Slider)
            .aria_label(self.label)
            .aria_value(format!("{}", state.read(cx).value().start()))
            .test_support()
            .flex_1()
            .min_w_0()
            .child(KitSlider::new(&state).horizontal().disabled(self.disabled))
    }
}

/// One mark on a [`SliderMarks`] bar.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderMark {
    /// Where along the slider's range, 0..1.
    pub at: f32,
    /// `None`: a plain mark; an intent colours it (a sound that plays, one that can't).
    pub intent: Option<crate::theme::Intent>,
}

/// Marks under a [`Slider`], on the same positions as its track (inset by the thumb's half width either side): a
/// timeline's notetracks under its frame slider.
///
/// # Use when
/// Showing where along a slider's range things happen.
/// # Don't use when
/// The marks are controls: they are drawn only.
#[derive(IntoElement)]
pub struct SliderMarks {
    id: ElementId,
    label: SharedString,
    marks: Vec<SliderMark>,
    /// The playhead, 0..1.
    at: Option<f32>,
}

impl SliderMarks {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, marks: Vec<SliderMark>) -> Self {
        SliderMarks { id: id.into(), label: label.into(), marks, at: None }
    }

    pub fn playhead(mut self, at: f32) -> Self {
        self.at = Some(at);
        self
    }
}

impl RenderOnce for SliderMarks {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = crate::theme::Theme::get(cx).palette;
        let track = div().relative().flex_1().h(gpui_kit::px(8.)).mx(gpui_kit::px(8.)).children(self.marks.iter().map(|m| {
            let color = m.intent.map_or(p.muted, |i| p.intent(i));
            div()
                .absolute()
                .top_0()
                .left(gpui_kit::relative(m.at.clamp(0., 1.)))
                .w(gpui_kit::px(2.))
                .h(gpui_kit::px(8.))
                .rounded(gpui_kit::px(1.))
                .bg(crate::theme::Theme::hsla(color))
        }));
        let track = match self.at {
            Some(at) => track.child(
                div().absolute().top_0().left(gpui_kit::relative(at.clamp(0., 1.))).w(gpui_kit::px(1.)).h(gpui_kit::px(8.)).bg(crate::theme::Theme::hsla(p.accent)),
            ),
            None => track,
        };
        div().id(self.id).role(Role::Group).aria_label(self.label).test_support().flex().w_full().child(track)
    }
}
