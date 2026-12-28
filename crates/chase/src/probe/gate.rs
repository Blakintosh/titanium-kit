//! Measured gate iterations: `Request::Timed`, which `gate` blocks in scenarios send (see scenario.rs).

use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Keystroke, Modifiers, PlatformInput, ScrollDelta, ScrollEvent, TouchPhase, Window, point, px,
};
#[cfg(feature = "inspect")]
use gpui_kit::{MouseButton, MouseMoveEvent};

use super::{Host, scroll_target};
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
            let event = ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(-delta))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
            Ok(format!("scrolled {delta} px"))
        }
        Request::Key { keys } => {
            for key in keys.split_whitespace() {
                let keystroke = Keystroke::parse_with_os(key, super::host_os()).map_err(|e| format!("{key}: {e}"))?;
                window.dispatch_keystroke(keystroke, cx);
            }
            Ok(format!("pressed {keys}"))
        }
        Request::Type { text } => {
            for ch in text.chars() {
                let key = if ch == ' ' { "space".to_string() } else { ch.to_string() };
                let keystroke = Keystroke::parse_with_os(&key, super::host_os()).map_err(|e| format!("{ch:?}: {e}"))?;
                window.dispatch_keystroke(keystroke, cx);
            }
            Ok(format!("typed {} characters", text.chars().count()))
        }
        // Every app's window has a size, so no host has to answer this one.
        Request::Set { key, value } if key == "size" => {
            let sides = value.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)));
            let (width, height) = sides.ok_or("set size <width>x<height>, in logical pixels")?;
            window.resize(gpui_kit::size(px(width), px(height)));
            Ok(format!("size {value}"))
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

/// How often the loops look at the thread's CPU time.
const TICK: Duration = Duration::from_millis(8);

/// A tick that used no more CPU than this is idle (a blinking caret's frame is under it).
const QUIET_MS: f64 = 0.4;

/// How long the thread must stay idle to count as settled: more than a frame of any refresh rate, so the frame the
/// input asked for has been drawn.
const IDLE_FOR: Duration = Duration::from_millis(60);

/// One measured iteration of a gate: the UI thread's own CPU time for the input and everything it sets off, until the
/// thread has been idle for `IDLE_FOR`. The app draws its own frames (nothing is forced, so only what the input made
/// dirty is drawn, as for a user), work other threads hand back and timers that fire later land in the same window,
/// and idle time costs nothing, so a debounce delay isn't charged. The clock is read every `TICK` while the probe
/// waits on a timer; presenting is part of the frames, so the numbers run a little above the C# ones, which stopped
/// before the compositor.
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
    // Without a thread clock a tick's wall time is all there is, and it is never idle: only `until` can end the wait.
    let busy = |ms: f64| clock.is_none() || ms > QUIET_MS;

    // Whatever the last step left (a debounce, a load, a frame) finishes first.
    let mut rested = true;
    let before_wait = Instant::now();
    let mut idle_since = Instant::now();
    let mut last = cycles();
    while idle_since.elapsed() < IDLE_FOR && clock.is_some() {
        cx.background_executor().timer(TICK).await;
        let now = cycles();
        if busy(spent(last, now, TICK)) {
            idle_since = Instant::now();
        }
        last = now;
        if before_wait.elapsed() > SETTLE_LIMIT {
            rested = false;
            break;
        }
    }

    let wall = Instant::now();
    let start = cycles();
    cx.update_window(window, |_, window, cx| apply_input(&action, host, window, cx)).map_err(|e| e.to_string())??;
    let mut charged = spent(start, cycles(), wall.elapsed());
    let mut busy_wall = wall.elapsed();
    let settle = Duration::from_millis(settle_ms.unwrap_or(0));
    let mut idle_since = Instant::now();
    let (mut ticks, mut last) = (0u32, cycles());
    let mut trace = vec![[0.0, charged as f32]];
    // (ms since the input, CPU so far) at every tick, for the worst 17 ms: Windows timers can fire every 15.6 ms or every
    // 8, so a window of ticks wouldn't be a frame's worth.
    let mut curve: Vec<(f64, f64)> = vec![(0.0, 0.0), (wall.elapsed().as_secs_f64() * 1000.0, charged)];
    let mut running = charged;
    let mut note: String;
    let mut settled = true;
    loop {
        cx.background_executor().timer(TICK).await;
        let now = cycles();
        let cost = spent(last, now, TICK);
        running += cost;
        if curve.len() < 4000 {
            curve.push((wall.elapsed().as_secs_f64() * 1000.0, running));
        }
        let (wanted, why) = match until.as_deref() {
            Some(selector) => seen(window, selector, cx),
            None => (true, String::new()),
        };
        note = why;
        // Looking at the tree costs CPU too; it isn't the app's, so the next tick starts after it.
        last = cycles();
        if !wanted || (clock.is_some() && busy(cost)) {
            charged += cost;
            busy_wall = wall.elapsed();
            idle_since = Instant::now();
            ticks += 1;
            if trace.len() < 400 {
                trace.push([(busy_wall.as_secs_f64() * 1000.0) as f32, cost as f32]);
            }
        }
        if wanted && idle_since.elapsed() >= IDLE_FOR && wall.elapsed() >= settle && (clock.is_some() || until.is_some()) {
            break;
        }
        if wall.elapsed() > SETTLE_LIMIT {
            if let Some(u) = until.as_deref().filter(|_| !wanted) {
                return Err(format!("{u} never became visible in {} s ({note})", SETTLE_LIMIT.as_secs()));
            }
            settled = false;
            break;
        }
    }
    let timing = Timing {
        cpu_ms: charged,
        wall_ms: busy_wall.as_secs_f64() * 1000.0,
        frames: ticks,
        thread_cpu: clock.is_some(),
        trace,
        peak_ms: worst_window(&curve, 17.0),
        rested,
        settled,
        note,
    };
    serde_json::to_string(&timing).map_err(|e| e.to_string())
}

/// The most CPU used inside any `span_ms` of `curve` (ms since the input, CPU so far), counting the input in the first
/// window. Two neighbouring points are always a window, however far apart: a tick that slept through several frames has
/// its CPU in it and nowhere to put it.
fn worst_window(curve: &[(f64, f64)], span_ms: f64) -> f64 {
    let mut worst = 0.0_f64;
    let mut from = 0;
    for to in 1..curve.len() {
        while from + 1 < to && curve[to].0 - curve[from].0 > span_ms {
            from += 1;
        }
        worst = worst.max(curve[to].1 - curve[from].1);
    }
    worst
}

/// Whether `selector` is visible now, and what was there if not.
#[cfg(feature = "inspect")]
fn seen(window: AnyWindowHandle, selector: &str, cx: &mut AsyncApp) -> (bool, String) {
    let looked = cx.update_window(window, |_, window, _| {
        let all = super::nodes(window);
        let matching: Vec<_> = all.iter().filter(|n| n.matches(selector)).collect();
        let visible = matching.iter().filter(|n| n.visible).count();
        (visible > 0, format!("{} elements, {} match, {visible} of them visible", all.len(), matching.len()))
    });
    looked.unwrap_or_else(|e| (false, format!("the window can't be read: {e}")))
}

#[cfg(not(feature = "inspect"))]
fn seen(_: AnyWindowHandle, _: &str, _: &mut AsyncApp) -> (bool, String) {
    (true, String::new())
}

#[cfg(test)]
mod tests {
    use super::worst_window;

    #[test]
    fn the_worst_window_is_a_frames_worth_whatever_the_tick_length() {
        // 8 ms ticks, a 15 ms frame split 9 + 6 across two of them, the input's 1 ms first.
        let eight = [(0.0, 0.0), (0.5, 1.0), (8.0, 10.0), (16.0, 16.0), (24.0, 16.2)];
        assert!((worst_window(&eight, 17.0) - 16.0).abs() < 1e-9);
        // 15.6 ms ticks, two frames of 15 ms each in separate ticks: a window never holds both.
        let slow = [(0.0, 0.0), (0.5, 1.0), (15.6, 16.0), (31.2, 31.0), (46.8, 31.2)];
        assert!((worst_window(&slow, 17.0) - 16.0).abs() < 1e-9, "{}", worst_window(&slow, 17.0));
        // A tick that slept through several frames still holds its CPU.
        let gap = [(0.0, 0.0), (0.5, 1.0), (60.0, 40.0)];
        assert!((worst_window(&gap, 17.0) - 39.0).abs() < 1e-9);
    }
}
