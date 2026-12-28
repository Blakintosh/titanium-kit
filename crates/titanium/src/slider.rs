//! A horizontal slider over a range of numbers (base's slider, drawn by Titanium): the value follows the app, and
//! the app hears each move and the release.

use std::cell::RefCell;
use std::rc::Rc;

use crate::focus::{Control as _, FocusRing as _};
use gpui_kit::base::slider::{SliderEvent, SliderState};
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
            .test_support()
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
            .flex_1()
            .min_w_0()
            .child(SliderView { state: state.clone(), disabled: self.disabled })
            .control(self.disabled)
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
        let track = div().relative().flex_1().h(gpui_kit::px(8.)).mx(gpui_kit::px(6.)).children(self.marks.iter().map(|m| {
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

/// The track, the filled part and the thumb. Base owns the pointer, the keys and the value; this is the drawing: a 4 px
/// recessed groove filled in the accent up to the value, a 12 px knob (light metal on a dark theme, white with its
/// contact shadow on a light one) that sinks while pressed, and a ring in the accent that grows round it under the
/// pointer or a press.
#[derive(IntoElement)]
struct SliderView {
    state: Entity<SliderState>,
    disabled: bool,
}

#[derive(Default)]
struct ThumbPointer {
    hovered: bool,
    pressed: bool,
}

impl RenderOnce for SliderView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::base::{Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack, Spring, spring};
        use gpui_kit::{MouseButton, px, relative};
        let percentage = self.state.read(cx).percentage();
        let theme = crate::theme::Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let wear = crate::elevation::control(cx);
        let (rim, forced) = (crate::elevation::pane_rim(cx), crate::theme::forced_colors(cx));
        let ring_color = p.accent.hsla();
        let id = self.state.entity_id();
        let pointer = window.use_keyed_state(("slider-thumb-ring", id), cx, |_, _| ThumbPointer::default());
        let (active, pressed) = { let p = pointer.read(cx); (p.hovered || p.pressed, p.pressed) };
        let grow = spring((("slider-thumb-ring", id), "end"), if active { 1. } else { 0. }, Spring::new(std::time::Duration::from_millis(180)), window, cx);
        let ring_width = px(3.) * grow;
        let ring = ring_color.alpha(0.5 * grow);
        let mut thumb = SliderThumb::new(&self.state).start(false).disabled(self.disabled);
        if !self.disabled {
            thumb = thumb
                .absolute()
                // A 12 px knob centred on the 4 px groove.
                .top(px(-4.))
                .left(relative(percentage.end))
                .ml(px(-6.))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .rounded(px(9999.))
                .size(px(12.))
                .cursor_pointer()
                .on_hover({
                    let pointer = pointer.clone();
                    move |entered, _, cx| {
                        let entered = *entered;
                        pointer.update(cx, |p, cx| {
                            if p.hovered != entered {
                                p.hovered = entered;
                                cx.notify();
                            }
                        })
                    }
                })
                // Base's thumb stops the press to own the drag, so it is read on the way down.
                .capture_any_mouse_down(press(&pointer, true))
                .capture_any_mouse_up(press(&pointer, false))
                .on_mouse_up_out(MouseButton::Left, press(&pointer, false))
                .child(
                    div()
                        .flex_none()
                        .absolute()
                        .top(-ring_width)
                        .left(-ring_width)
                        .right(-ring_width)
                        .bottom(-ring_width)
                        .rounded(px(9999.))
                        .border(ring_width)
                        .border_color(ring),
                )
                .child({
                    // The knob: pressed, it sinks a notch and loses its contact shadow; it never moves or grows. On a dark
                    // theme a raised-grey knob would read as a hole in the track, so it is a light metal there. A
                    // contrast theme gets the text colour whole.
                    let (rest, sunk) = if forced {
                        (p.fg, p.fg)
                    } else if dark {
                        (p.fg.with_alpha(0.88), crate::button::notch(p.fg, -3.).with_alpha(0.88))
                    } else {
                        (p.raised, crate::button::pressed_fill(&p, dark))
                    };
                    let knob = div().flex_shrink_0().size_full().rounded(px(9999.)).border_1().border_color(rim);
                    if pressed {
                        knob.bg(sunk.hsla())
                    } else {
                        knob.bg(rest.hsla()).shadow(wear)
                    }
                });
        }
        let mut track = SliderTrack::new(&self.state).disabled(self.disabled).flex().items_center().h_6().w_full().flex_shrink_0();
        if !self.disabled {
            track = track.cursor_pointer();
        }
        BaseSlider::new(&self.state)
            .disabled(self.disabled)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .w_full()
            .bg(gpui_kit::transparent_black())
            .text_color(crate::theme::Theme::get(cx).palette.fg.hsla())
            .child(
                track.child(
                    SliderIndicator::new(&self.state)
                        .relative()
                        .w_full()
                        .h(px(4.))
                        // The groove is its own layer under the fill and the knob: a border on the indicator itself
                        // would be painted over the knob. It is a recessed well, milled into the surface.
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .rounded(px(9999.))
                                .bg(p.sunken.hsla())
                                .border_1()
                                .border_color(rim)
                                .shadow(crate::elevation::recessed(cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(relative(percentage.start))
                                .right(relative(1. - percentage.end))
                                .bg(if self.disabled { p.border_strong.hsla() } else { p.accent.hsla() })
                                .rounded(px(9999.)),
                        )
                        .child(thumb),
                ),
            )
    }
}

/// Records a press on the thumb (or its end), for the ring.
fn press<E>(pointer: &Entity<ThumbPointer>, down: bool) -> impl Fn(&E, &mut Window, &mut App) + use<E> {
    let pointer = pointer.clone();
    move |_, _, cx| {
        pointer.update(cx, |p, cx| {
            if p.pressed != down {
                p.pressed = down;
                cx.notify();
            }
        })
    }
}
