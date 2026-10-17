//! Measured gate iterations: `Request::Timed`, which `gate` blocks in scenarios send (see scenario.rs).

use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Keystroke, Modifiers, PlatformInput, ScrollDelta, ScrollWheelEvent, TouchPhase, Window, point, px,
};
#[cfg(feature = "inspect")]
use gpui_kit::{MouseButton, MouseMoveEvent};

use super::{Host, next_frame, scroll_target};
use crate::protocol::{Request, Timing};

#[cfg(windows)]
type Clock = winx::thread_clock::ThreadClock;
#[cfg(not(windows))]
type Clock = ();

/// The input requests, applied to `window` the way a user's input arrives. `handle` and `timed` share them.
pub(super) fn apply_input(request: &Request, host: &Host, window: &mut Window, cx: &mut App) -> Result<String, String> {
    match request {
        #[cfg(feature = "inspect")]
        Request::Click { selector, right } => {
            let node = super::find(window, selector)?;
            let [x, y, w, h] = node.bounds;
            let button = if *right { MouseButton::Right } else { MouseButton::Left };
            super::click(window, point(px(x + w / 2.), px(y + h / 2.)), button, cx);
            Ok(format!("clicked {}", node.line()))
        }
        #[cfg(feature = "inspect")]
        Request::Hover { selector } => {
            let node = super::find(window, selector)?;
            let [x, y, w, h] = node.bounds;
            let position = point(px(x + w / 2.), px(y + h / 2.));
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() }),
                cx,
            );
            Ok(format!("hovered {}", node.line()))
        }
        Request::Scroll { selector, delta } => {
            let position = scroll_target(window, selector.as_deref())?;
            let event = ScrollWheelEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(-delta))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
            };
            window.dispatch_event(PlatformInput::ScrollWheel(event), cx);
            Ok(format!("scrolled {delta} px"))
        }
        Request::Key { keys } => {
            for key in keys.split_whitespace() {
                let keystroke = Keystroke::parse(key).map_err(|e| format!("{key}: {e}"))?;
                window.dispatch_keystroke(keystroke, cx);
            }
            Ok(format!("pressed {keys}"))
        }
        Request::Type { text } => {
            for ch in text.chars() {
                let key = if ch == ' ' { "space".to_string() } else { ch.to_string() };
                let keystroke = Keystroke::parse(&key).map_err(|e| format!("{ch:?}: {e}"))?;
                window.dispatch_keystroke(keystroke, cx);
            }
            Ok(format!("typed {} characters", text.chars().count()))
        }
        Request::Set { key, value } => (host.set)(key, value, window, cx),
        _ => Err("a timed step is a key, type, click, hover, scroll or set".into()),
    }
}

/// The calling thread's clock, calibrated on first use (about 0.1 s of spinning). `None` off Windows or when the
/// cycle counter is missing: gates then fall back to wall time.
#[cfg(windows)]
fn clock() -> Option<Clock> {
    static CLOCK: std::sync::OnceLock<Option<Clock>> = std::sync::OnceLock::new();
    *CLOCK.get_or_init(winx::thread_clock::ThreadClock::calibrate)
}

#[cfg(not(windows))]
fn clock() -> Option<Clock> {
    None
}

#[cfg(windows)]
fn cycles() -> u64 {
    winx::thread_clock::cycles().unwrap_or(0)
}

#[cfg(not(windows))]
fn cycles() -> u64 {
    0
}

#[cfg(windows)]
fn cpu_ms(clock: &Clock, from: u64, to: u64) -> f64 {
    clock.ms_between(from, to)
}

#[cfg(not(windows))]
fn cpu_ms(_: &Clock, _: u64, _: u64) -> f64 {
    0.0
}

/// How long an iteration may take to settle before it is an error rather than a number.
const SETTLE_LIMIT: Duration = Duration::from_secs(5);

/// One measured iteration of a gate. Frames are the platform's own (`next_frame`), so work the input leaves for later
/// frames, and results that arrive from other threads, are all counted, as the C# gates counted queued jobs and
/// layout. The number is the UI thread's CPU time for the input, the first frame after it, and every later frame that
/// had work in it (cost more than a resting frame); the quiet frames that prove the app is idle are not charged, so a
/// timer firing 150 ms later is counted without the idle frames before it. Presenting is in the frame, so these numbers
/// run a little above the C# ones, which stopped before the compositor.
pub(super) async fn timed(
    action: Request,
    until: Option<String>,
    settle_ms: Option<u64>,
    window: AnyWindowHandle,
    host: &Host,
    cx: &mut AsyncApp,
) -> Result<String, String> {
    if until.is_some() && !cfg!(feature = "inspect") {
        return Err("`until` needs the `inspect` feature".into());
    }
    let clock = clock();
    let spent = |from: u64, to: u64, wall: Duration| match &clock {
        Some(c) => cpu_ms(c, from, to),
        None => wall.as_secs_f64() * 1000.0,
    };
    // The window at rest: what a frame costs when nothing has happened. The first frame settles what the last step left.
    next_frame(window, cx).await?;
    let mut rest = f64::MAX;
    for _ in 0..4 {
        let (before, at) = (cycles(), Instant::now());
        next_frame(window, cx).await?;
        rest = rest.min(spent(before, cycles(), at.elapsed()));
        if clock.is_none() {
            break;
        }
    }
    let busy_over = rest * 1.5 + 0.25;

    let wall = Instant::now();
    let start = cycles();
    cx.update_window(window, |_, window, cx| apply_input(&action, host, window, cx)).map_err(|e| e.to_string())??;
    let mut charged = spent(start, cycles(), wall.elapsed());
    let mut busy_wall = wall.elapsed();
    let settle = Duration::from_millis(settle_ms.unwrap_or(0));
    let (mut frames, mut quiet) = (0u32, 0u32);
    loop {
        let (before, at) = (cycles(), Instant::now());
        next_frame(window, cx).await?;
        let (now, took) = (cycles(), at.elapsed());
        frames += 1;
        let wanted = until.as_deref().is_none_or(|selector| seen(window, selector, cx));
        let cost = spent(before, now, took);
        if frames == 1 || !wanted || cost > busy_over {
            charged += cost;
            busy_wall = wall.elapsed();
            quiet = 0;
        } else {
            quiet += 1;
        }
        if frames >= 2 && quiet >= 2 && wanted && wall.elapsed() >= settle {
            break;
        }
        if wall.elapsed() > SETTLE_LIMIT {
            let waiting = until.map_or(String::new(), |u| format!(" (waiting for {u})"));
            return Err(format!("not settled after {} s{waiting}", SETTLE_LIMIT.as_secs()));
        }
    }
    let timing = Timing {
        cpu_ms: charged,
        wall_ms: busy_wall.as_secs_f64() * 1000.0,
        frames,
        thread_cpu: clock.is_some(),
    };
    serde_json::to_string(&timing).map_err(|e| e.to_string())
}

/// Whether `selector` is visible now.
#[cfg(feature = "inspect")]
fn seen(window: AnyWindowHandle, selector: &str, cx: &mut AsyncApp) -> bool {
    cx.update_window(window, |_, window, _| super::nodes(window).iter().any(|n| n.visible && n.matches(selector))).unwrap_or(false)
}

#[cfg(not(feature = "inspect"))]
fn seen(_: AnyWindowHandle, _: &str, _: &mut AsyncApp) -> bool {
    true
}
