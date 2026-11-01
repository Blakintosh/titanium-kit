//! Input beyond a plain click: other buttons, double-clicks, held modifiers, a key in the middle of a drag, a key held
//! for a while, and a mouse button held across several requests. Every event goes through `Window::dispatch_event`
//! the way a real one does, with a frame drawn between the steps of a gesture.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui_kit::AppContext as _;
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, Capslock, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, NavigationDirection, PlatformInput, Point, Window, point, px,
};

#[cfg(feature = "inspect")]
use super::find;
use super::next_frame;
use crate::protocol::{Mods, check_button, normalize_key};

thread_local! {
    /// The button `MouseDown` is holding, with the modifiers it was pressed with and where the pointer is.
    static HELD: Cell<Option<(MouseButton, Point<gpui_kit::Pixels>, Modifiers)>> = const { Cell::new(None) };
}

pub(super) fn gpui_mods(text: &str) -> Result<Modifiers, String> {
    let m = Mods::parse(text)?;
    Ok(Modifiers { control: m.ctrl, shift: m.shift, alt: m.alt, platform: m.platform, function: false })
}

pub(super) fn mouse_button(name: &str) -> Result<MouseButton, String> {
    Ok(match check_button(name)? {
        "right" => MouseButton::Right,
        "middle" => MouseButton::Middle,
        "back" => MouseButton::Navigate(NavigationDirection::Back),
        "forward" => MouseButton::Navigate(NavigationDirection::Forward),
        _ => MouseButton::Left,
    })
}

/// An element's centre, or `x,y` in window pixels.
pub(super) fn resolve_point(window: &Window, at: &str) -> Result<Point<gpui_kit::Pixels>, String> {
    if let Some((x, y)) = at.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))) {
        return Ok(point(px(x), px(y)));
    }
    #[cfg(feature = "inspect")]
    {
        let [x, y, w, h] = find(window, at)?.bounds;
        Ok(point(px(x + w / 2.), px(y + h / 2.)))
    }
    #[cfg(not(feature = "inspect"))]
    {
        let _ = window;
        Err(format!("selectors need the `inspect` feature; use x,y instead of {at}"))
    }
}

/// Tells the window which modifier keys are down (apps that watch for the change, not only the mouse event's copy).
pub(super) fn set_modifiers(window: &mut Window, modifiers: Modifiers, cx: &mut App) {
    if window.modifiers() != modifiers {
        window.dispatch_event(PlatformInput::ModifiersChanged(ModifiersChangedEvent { modifiers, capslock: Capslock::default() }), cx);
    }
}

/// A click of `button`, `clicks` times in a row at the element or point `at`, with `mods` held.
pub(super) fn mouse(window: &mut Window, at: &str, button: &str, mods: &str, clicks: u32, cx: &mut App) -> Result<String, String> {
    let position = resolve_point(window, at)?;
    let (button, modifiers) = (mouse_button(button)?, gpui_mods(mods)?);
    set_modifiers(window, modifiers, cx);
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
    for n in 1..=clicks.max(1) as usize {
        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: n, first_mouse: false }), cx);
        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: n }), cx);
    }
    set_modifiers(window, Modifiers::default(), cx);
    Ok(format!("{} × {clicks} at {position:?}{}", format!("{button:?}").to_lowercase(), if mods.is_empty() { String::new() } else { format!(" with {mods}") }))
}

#[derive(Clone, Copy)]
enum Phase {
    Press,
    Move,
    Release,
}

fn gesture(window: &mut Window, phase: Phase, position: Point<gpui_kit::Pixels>, button: MouseButton, modifiers: Modifiers, cx: &mut App) {
    match phase {
        Phase::Press => {
            set_modifiers(window, modifiers, cx);
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
            window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }), cx);
        }
        Phase::Move => {
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), modifiers }), cx);
        }
        Phase::Release => {
            window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }), cx);
            set_modifiers(window, Modifiers::default(), cx);
        }
    }
}

const STEPS: usize = 12;

/// Moves from `from` by `by` in steps, a frame drawn before each, the way a hand does.
async fn move_by(
    from: Point<gpui_kit::Pixels>,
    by: [f32; 2],
    button: MouseButton,
    modifiers: Modifiers,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Point<gpui_kit::Pixels>, String> {
    let mut position = from;
    for i in 1..=STEPS {
        next_frame(window, cx).await?;
        let t = i as f32 / STEPS as f32;
        position = point(from.x + px(by[0]) * t, from.y + px(by[1]) * t);
        cx.update_window(window, |_, window, cx| gesture(window, Phase::Move, position, button, modifiers, cx)).map_err(|e| e.to_string())?;
    }
    Ok(position)
}

/// Press at `from`, move by `by`, optionally press `then_key` while still held, release. All with `mods` held.
pub(super) async fn drag(
    from: &str,
    by: [f32; 2],
    button: &str,
    mods: &str,
    then_key: Option<&str>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<String, String> {
    let (button, modifiers) = (mouse_button(button)?, gpui_mods(mods)?);
    let key = then_key.map(|k| Keystroke::parse_with_os(&normalize_key(k), super::host_os()).map_err(|e| format!("{k}: {e}"))).transpose()?;
    let mut start = point(px(0.), px(0.));
    cx.update_window(window, |_, window, cx| {
        start = resolve_point(window, from)?;
        gesture(window, Phase::Press, start, button, modifiers, cx);
        Ok::<(), String>(())
    })
    .map_err(|e| e.to_string())??;
    let position = move_by(start, by, button, modifiers, window, cx).await?;
    next_frame(window, cx).await?;
    if let Some(key) = key {
        cx.update_window(window, |_, window, cx| {
            window.dispatch_keystroke(key.clone(), cx);
        })
        .map_err(|e| e.to_string())?;
        next_frame(window, cx).await?;
    }
    cx.update_window(window, |_, window, cx| gesture(window, Phase::Release, position, button, modifiers, cx)).map_err(|e| e.to_string())?;
    Ok(format!("dragged from {start:?} by {by:?}{}", then_key.map_or(String::new(), |k| format!(", pressing {k} before the release"))))
}

/// Presses the left button at `at` and keeps it down.
pub(super) fn mouse_down(window: &mut Window, at: &str, mods: &str, cx: &mut App) -> Result<String, String> {
    if HELD.get().is_some() {
        return Err("a mouse button is already down: `mouse-up` first".into());
    }
    let (position, modifiers) = (resolve_point(window, at)?, gpui_mods(mods)?);
    gesture(window, Phase::Press, position, MouseButton::Left, modifiers, cx);
    HELD.set(Some((MouseButton::Left, position, modifiers)));
    Ok(format!("holding the left button at {position:?}"))
}

/// Moves the held button by `by`.
pub(super) async fn mouse_move(by: [f32; 2], window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<String, String> {
    let (button, from, modifiers) = HELD.get().ok_or("no button is down: `mouse-down` first")?;
    let position = move_by(from, by, button, modifiers, window, cx).await?;
    HELD.set(Some((button, position, modifiers)));
    Ok(format!("moved to {position:?}"))
}

/// Releases the held button where the pointer is.
pub(super) fn mouse_up(window: &mut Window, cx: &mut App) -> Result<String, String> {
    let (button, position, modifiers) = HELD.take().ok_or("no button is down: `mouse-down` first")?;
    gesture(window, Phase::Release, position, button, modifiers, cx);
    Ok(format!("released at {position:?}"))
}

fn parse_key(keys: &str) -> Result<Keystroke, String> {
    Keystroke::parse_with_os(&normalize_key(keys), super::host_os()).map_err(|e| format!("{keys}: {e}"))
}

/// Presses `keys` and leaves them down.
pub(super) fn key_down(window: &mut Window, keys: &str, cx: &mut App) -> Result<String, String> {
    window.dispatch_keystroke(parse_key(keys)?, cx);
    Ok(format!("holding {keys}"))
}

/// Releases `keys`.
pub(super) fn key_up(window: &mut Window, keys: &str, cx: &mut App) -> Result<String, String> {
    let mut keystroke = parse_key(keys)?;
    keystroke.key_char = None;
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    Ok(format!("released {keys}"))
}

/// Holds `keys` for `ms`, a frame drawn at a time, repeating after half a second as the OS does; then releases.
pub(super) async fn hold_key(keys: &str, ms: u64, window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<String, String> {
    let keystroke = parse_key(keys)?;
    cx.update_window(window, |_, window, cx| {
        window.dispatch_keystroke(keystroke.clone(), cx);
    })
    .map_err(|e| e.to_string())?;
    let started = Instant::now();
    let mut repeated = Duration::ZERO;
    while started.elapsed() < Duration::from_millis(ms) {
        next_frame(window, cx).await?;
        let held = started.elapsed();
        if held >= Duration::from_millis(500) && held - repeated >= Duration::from_millis(33) {
            repeated = held;
            let repeat = KeyDownEvent { keystroke: keystroke.clone(), is_held: true, prefer_character_input: false };
            cx.update_window(window, |_, window, cx| {
                window.dispatch_event(PlatformInput::KeyDown(repeat), cx);
            })
            .map_err(|e| e.to_string())?;
        }
    }
    let mut released = keystroke;
    released.key_char = None;
    cx.update_window(window, |_, window, cx| {
        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: released }), cx);
    })
    .map_err(|e| e.to_string())?;
    Ok(format!("held {keys} for {} ms", started.elapsed().as_millis()))
}
