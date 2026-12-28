//! The in-app probe, for debug and profiling builds.
//!
//! - Feature `probe`: input dispatch, `set`, `wait` and `perf`. No test-support, so it measures the app as shipped.
//! - Feature `inspect` (implies `probe`): adds `tree`, `shot` and selector-based `click`. It turns on GPUI's
//!   test-support for `render_to_image` and GPUI Kit's observation registry.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use anyhow::Context as _;
#[cfg(feature = "inspect")]
use gpui_kit::base::test_support;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Keystroke, Modifiers, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent,
    TouchPhase, Window, point, px,
};
#[cfg(feature = "inspect")]
use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
use smol::channel::{Sender, bounded, unbounded};

#[cfg(feature = "inspect")]
use crate::protocol::Node;
use crate::protocol::{Request, Response, Session, crash_file, sessions_dir};

mod gate;
mod input;

/// Handles `chase set <key> <value>` (theme, story, size, …). Returns a one-line confirmation.
pub type SetHandler = Box<dyn Fn(&str, &str, &mut Window, &mut App) -> Result<String, String>>;

/// What the probe needs from the app it's embedded in.
pub struct Host {
    pub set: SetHandler,
}

type Job = (Request, Sender<Response>);

/// Leaves what a panic on this thread (the UI thread, so the app is over) said where `chase` finds it, ahead of
/// whatever the app itself does about a crash.
fn report_crashes(pid: u32) {
    let file = crash_file(pid);
    std::fs::remove_file(&file).ok(); // Windows reuses process ids.
    let ui = std::thread::current().id();
    let app = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui {
            std::fs::write(&file, info.to_string()).ok();
        }
        app(info);
    }));
}

/// Starts the probe for `window`. Announces itself in `sessions_dir()/<pid>.json`.
pub fn start(window: AnyWindowHandle, target: &str, host: Host, cx: &mut App) -> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").context("binding the chase probe")?;
    let port = listener.local_addr()?.port();
    let dir = sessions_dir();
    std::fs::create_dir_all(&dir)?;
    let session = Session { pid: std::process::id(), port, target: target.to_string() };
    report_crashes(session.pid);
    std::fs::write(dir.join(format!("{}.json", session.pid)), serde_json::to_vec(&session)?)?;

    let (jobs_tx, jobs_rx) = unbounded::<Job>();
    std::thread::Builder::new().name("chase-probe".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            serve(stream, &jobs_tx);
        }
    })?;

    cx.spawn(async move |cx| {
        while let Ok((request, reply)) = jobs_rx.recv().await {
            let response = match handle(request, window, &host, cx).await {
                Ok(text) => Response::Ok { text },
                Err(message) => Response::Err { message },
            };
            reply.send(response).await.ok();
        }
    })
    // detach: the probe lives as long as the app.
    .detach();
    Ok(())
}

/// One client connection: JSON lines in, JSON lines out. Runs on the probe thread.
fn serve(stream: TcpStream, jobs: &Sender<Job>) {
    let Ok(mut writer) = stream.try_clone() else { return };
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        let response = match serde_json::from_str::<Request>(&line) {
            Ok(request) => {
                let (tx, rx) = bounded(1);
                if jobs.send_blocking((request, tx)).is_err() {
                    return;
                }
                rx.recv_blocking().unwrap_or(Response::Err { message: "the app closed".into() })
            }
            Err(error) => Response::Err { message: format!("bad request: {error}") },
        };
        let Ok(json) = serde_json::to_string(&response) else { return };
        if writeln!(writer, "{json}").is_err() {
            return;
        }
    }
}

async fn handle(request: Request, window: AnyWindowHandle, host: &Host, cx: &mut AsyncApp) -> Result<String, String> {
    // The newest open window: a tool window the app opened (Export2Rust, Project analysis) until it closes.
    let window = cx.update(|cx| cx.windows().into_iter().max_by_key(|w| w.window_id().as_u64())).unwrap_or(window);
    let on_window = |cx: &mut AsyncApp, f: &mut dyn FnMut(&mut Window, &mut App) -> Result<String, String>| {
        cx.update_window(window, |_, window, cx| f(window, cx)).map_err(|e| e.to_string())?
    };
    match request {
        #[cfg(feature = "inspect")]
        Request::Tree => {
            settle_tooltip(window, cx).await?;
            on_window(cx, &mut |window: &mut Window, _: &mut App| {
            let nodes = nodes(window);
            Ok(nodes.iter().map(Node::line).collect::<Vec<_>>().join("\n"))
            })
        }
        #[cfg(feature = "inspect")]
        Request::Shot { selector, out } => {
            next_frame(window, cx).await?;
            on_window(cx, &mut |window: &mut Window, _: &mut App| shot(window, selector.as_deref(), &out))
        }
        #[cfg(feature = "inspect")]
        request @ Request::Click { .. } => on_window(cx, &mut |window: &mut Window, cx: &mut App| gate::apply_input(&request, host, window, cx)),
        #[cfg(feature = "inspect")]
        Request::Query { selector } => {
            settle_tooltip(window, cx).await?;
            on_window(cx, &mut |window: &mut Window, _: &mut App| query(window, &selector))
        }
        #[cfg(feature = "inspect")]
        Request::Pointer => on_window(cx, &mut |window: &mut Window, _: &mut App| Ok(pointer(window))),
        #[cfg(feature = "inspect")]
        request @ Request::Hover { .. } => on_window(cx, &mut |window: &mut Window, cx: &mut App| gate::apply_input(&request, host, window, cx)),
        #[cfg(feature = "inspect")]
        Request::Drag { from, by } => input::drag(&from, by, "", "", None, window, cx).await,
        Request::DragWith { from, by, mods, then_key, button } => input::drag(&from, by, &button, &mods, then_key.as_deref(), window, cx).await,
        Request::Mouse { selector, button, mods, clicks } => {
            on_window(cx, &mut |window: &mut Window, cx: &mut App| input::mouse(window, &selector, &button, &mods, clicks, cx))
        }
        Request::MouseDown { at, mods } => on_window(cx, &mut |window: &mut Window, cx: &mut App| input::mouse_down(window, &at, &mods, cx)),
        Request::MouseMove { by, .. } => input::mouse_move(by, window, cx).await,
        Request::MouseUp { .. } => on_window(cx, &mut |window: &mut Window, cx: &mut App| input::mouse_up(window, cx)),
        Request::HoldKey { keys, ms } => input::hold_key(&keys, ms, window, cx).await,
        Request::KeyDown { keys } => on_window(cx, &mut |window: &mut Window, cx: &mut App| input::key_down(window, &keys, cx)),
        Request::KeyUp { keys } => on_window(cx, &mut |window: &mut Window, cx: &mut App| input::key_up(window, &keys, cx)),
        Request::Tooltip => {
            settle_tooltip(window, cx).await?;
            crate::hints::tooltip().ok_or_else(|| "no tooltip is showing".to_string())
        }
        #[cfg(not(feature = "inspect"))]
        Request::Tree
        | Request::Shot { .. }
        | Request::Click { .. }
        | Request::Hover { .. }
        | Request::Drag { .. }
        | Request::Query { .. }
        | Request::Pointer => {
            Err("this build has the probe without `inspect`: tree, shot and click need it".into())
        }
        Request::Perf { selector, steps, delta, keys } => {
            next_frame(window, cx).await?;
            on_window(cx, &mut |window: &mut Window, cx: &mut App| perf(window, selector.as_deref(), steps, delta, keys.as_deref(), cx))
        }
        request @ (Request::Scroll { .. } | Request::Key { .. } | Request::Type { .. } | Request::Set { .. }) => {
            on_window(cx, &mut |window: &mut Window, cx: &mut App| gate::apply_input(&request, host, window, cx))
        }
        Request::Timed { action, until, settle_ms } => gate::timed(*action, until, settle_ms, window, host, cx).await,
        Request::Wait => next_frame(window, cx).await.map(|()| "drawn".into()),
        Request::Quit => {
            // Shortly after replying: quitting ends the process, reply and all.
            cx.spawn(async |cx: &mut AsyncApp| {
                cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
            Ok("quitting".into())
        }
    }
}

/// Finds out whether the tooltip Titanium last noted is still up (see `hints::begin_frame_check`). Free when none was.
async fn settle_tooltip(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(), String> {
    if crate::hints::tooltip().is_none() {
        return Ok(());
    }
    crate::hints::begin_frame_check();
    next_frame(window, cx).await?;
    next_frame(window, cx).await?;
    crate::hints::expire_unseen();
    Ok(())
}

/// The OS a typed keystroke is read for (`secondary-` and the like): the one chase runs on.
pub(crate) fn host_os() -> gpui_kit::OperatingSystem {
    if cfg!(target_os = "macos") {
        gpui_kit::OperatingSystem::Mac
    } else if cfg!(windows) {
        gpui_kit::OperatingSystem::Windows
    } else {
        gpui_kit::OperatingSystem::Linux
    }
}

/// Waits until the window has drawn a fresh frame.
pub async fn next_frame(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(), String> {
    let (tx, rx) = bounded::<()>(1);
    cx.update_window(window, |_, window, _| {
        window.on_next_frame(move |_, _| {
            tx.try_send(()).ok();
        });
        window.refresh();
    })
    .map_err(|e| e.to_string())?;
    rx.recv().await.map_err(|_| "the window closed before drawing".to_string())
}

#[cfg(feature = "inspect")]
fn nodes(window: &Window) -> Vec<Node> {
    let mut nodes: Vec<Node> = test_support::snapshots(window)
        .into_iter()
        .map(|s| {
            let mut states = Vec::new();
            if s.checked() == Some(true) {
                states.push("checked".into());
            }
            if s.selected() == Some(true) {
                states.push("selected".into());
            }
            if s.expanded() == Some(true) {
                states.push("expanded".into());
            }
            if s.disabled() == Some(true) {
                states.push("disabled".into());
            }
            if s.focused() == Some(true) {
                states.push("focused".into());
            }
            let b = s.bounds();
            let path = compact_path(s.path());
            let role = s.role().map(|r| format!("{r:?}"));
            // What the app noted that GPUI can't say: disabled, and menu items' check marks.
            let hint = crate::hints::lookup(path.rsplit('/').next().unwrap_or(""), role.as_deref(), s.label());
            if hint.checked == Some(true) && !states.iter().any(|x| x == "checked") {
                states.push("checked".into());
            }
            if hint.disabled == Some(true) && !states.iter().any(|x| x == "disabled") {
                states.push("disabled".into());
            }
            Node {
                path,
                role,
                label: s.label().map(str::to_string),
                value: s.value().map(str::to_string),
                states,
                bounds: [
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height),
                ],
                visible: s.visible(),
                tooltip: None,
            }
        })
        .collect();
    // The tooltip that is up belongs to the smallest visible element under the pointer.
    if let Some(text) = crate::hints::tooltip() {
        let p = window.mouse_position();
        let (x, y) = (f32::from(p.x), f32::from(p.y));
        let under = nodes
            .iter_mut()
            .filter(|n| n.visible && x >= n.bounds[0] && x < n.bounds[0] + n.bounds[2] && y >= n.bounds[1] && y < n.bounds[1] + n.bounds[3])
            .min_by(|a, b| (a.bounds[2] * a.bounds[3]).total_cmp(&(b.bounds[2] * b.bounds[3])));
        if let Some(node) = under {
            node.tooltip = Some(text);
        }
    }
    nodes
}

#[cfg(feature = "inspect")]
fn find(window: &Window, selector: &str) -> Result<Node, String> {
    let mut found: Vec<Node> = nodes(window).into_iter().filter(|n| n.matches(selector)).collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!("nothing matches {selector}")),
        _ => Err(format!(
            "{selector} matches {} elements; narrow it:\n{}",
            found.len(),
            found.iter().map(Node::line).collect::<Vec<_>>().join("\n")
        )),
    }
}

#[cfg(feature = "inspect")]
fn click(window: &mut Window, position: Point<gpui_kit::Pixels>, button: MouseButton, cx: &mut App) {
    let modifiers = Modifiers::default();
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }),
        cx,
    );
}

#[cfg(feature = "inspect")]
fn query(window: &Window, selector: &str) -> Result<String, String> {
    let found: Vec<Node> = nodes(window).into_iter().filter(|n| n.matches(selector)).collect();
    serde_json::to_string(&found).map_err(|e| e.to_string())
}

/// Where the pointer is, and the innermost (smallest) visible element under it.
#[cfg(feature = "inspect")]
fn pointer(window: &Window) -> String {
    let p = window.mouse_position();
    let (x, y) = (f32::from(p.x), f32::from(p.y));
    let under = nodes(window)
        .into_iter()
        .filter(|n| n.visible && x >= n.bounds[0] && x < n.bounds[0] + n.bounds[2] && y >= n.bounds[1] && y < n.bounds[1] + n.bounds[3])
        .min_by(|a, b| (a.bounds[2] * a.bounds[3]).total_cmp(&(b.bounds[2] * b.bounds[3])));
    match under {
        Some(node) => format!("pointer ({x:.0},{y:.0}) over {}", node.line()),
        None => format!("pointer ({x:.0},{y:.0}) over nothing observed"),
    }
}

#[cfg(feature = "inspect")]
fn shot(window: &Window, selector: Option<&str>, out: &str) -> Result<String, String> {
    let image = window.render_to_image().map_err(|e| format!("render_to_image: {e}"))?;
    let image = match selector {
        None => image,
        Some(selector) => {
            let node = find(window, selector)?;
            let scale = window.scale_factor();
            let [x, y, w, h] = node.bounds.map(|v| (v * scale).max(0.0));
            let (x, y) = (x as u32, y as u32);
            let w = (w as u32).min(image.width().saturating_sub(x));
            let h = (h as u32).min(image.height().saturating_sub(y));
            image::imageops::crop_imm(&image, x, y, w, h).to_image()
        }
    };
    if let Some(parent) = std::path::Path::new(out).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    image.save(out).map_err(|e| format!("saving {out}: {e}"))?;
    Ok(format!("{out} ({}×{})", image.width(), image.height()))
}

/// One frame for a sweep (`titanium-story --sweep`): the window as `png`, and beside it the tree as JSON,
/// `{"scale": …, "nodes": […]}`, so `chase review` can say which element a clicked pixel belongs to.
#[cfg(feature = "inspect")]
pub fn capture(window: &Window, png: &std::path::Path) -> Result<(), String> {
    shot(window, None, &png.to_string_lossy())?;
    let tree = serde_json::json!({ "scale": window.scale_factor(), "nodes": nodes(window) });
    let json = serde_json::to_vec(&tree).map_err(|e| e.to_string())?;
    let path = png.with_extension("json");
    std::fs::write(&path, json).map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Ends a sweep: `sweep.json` (what `chase review` reads) when it finished, `sweep-error.txt` (what `chase sweep`
/// reports) when it didn't.
pub fn finish_sweep(dir: &std::path::Path, outcome: Result<&serde_json::Value, &str>) -> Result<(), String> {
    let (path, bytes) = match outcome {
        Ok(manifest) => (dir.join("sweep.json"), serde_json::to_vec_pretty(manifest).map_err(|e| e.to_string())?),
        Err(error) => (dir.join("sweep-error.txt"), error.as_bytes().to_vec()),
    };
    std::fs::write(&path, bytes).map_err(|e| format!("writing {}: {e}", path.display()))
}

#[cfg(feature = "inspect")]
/// Keeps the ids people wrote (`story/build`) and drops GPUI's own segments (views, type names, root).
fn compact_path(path: &[gpui_kit::ElementId]) -> String {
    let parts: Vec<String> = path
        .iter()
        .map(|id| format!("{id}"))
        .filter(|s| {
            !s.contains("::")
                && !s.contains(std::path::MAIN_SEPARATOR)
                // Drop generated view and dialog numbers, keeping authored names such as
                // dialog-primary so Save in a modal and Save on the toolbar can be distinguished.
                && s.strip_prefix("view-").or_else(|| s.strip_prefix("dialog-")).is_none_or(|n| n.parse::<u64>().is_err())
                && !matches!(s.as_str(), "root" | "fade-in" | "slide-down" | "slide-down-shadow" | "dialog-body" | "0")
        })
        .collect();
    parts.join("/")
}

#[cfg(all(test, feature = "inspect"))]
#[test]
fn compact_paths_keep_named_dialog_actions_and_view_controls() {
    for id in ["dialog-primary", "dialog-secondary", "dialog-cancel", "view-settings"] {
        let path = ["root", "view-391", "dialog", "dialog-0", "dialog-body", id].map(gpui_kit::ElementId::from);
        assert_eq!(compact_path(&path), format!("dialog/{id}"));
    }
}

/// Times `steps` scroll frames on the UI thread: dispatch the wheel event, then `Window::draw` (layout, prepaint,
/// paint, scene build). This is the cost the 16 ms budget is about. Presenting (GPU submit and vsync) happens on the
/// platform's next frame and is excluded, because `Window::present` isn't public.
fn perf(window: &mut Window, selector: Option<&str>, steps: u32, delta: f32, keys: Option<&str>, cx: &mut App) -> Result<String, String> {
    let keys: Vec<Keystroke> = match keys {
        Some(keys) => keys.split_whitespace().map(|k| Keystroke::parse_with_os(k, host_os()).map_err(|e| format!("{k}: {e}"))).collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    let position = if keys.is_empty() { scroll_target(window, selector)? } else { window_centre(window) };
    let modifiers = Modifiers::default();
    let mut input = Vec::with_capacity(steps as usize);
    let mut draw = Vec::with_capacity(steps as usize);
    for step in 0..steps {
        // Down for the first half, back up for the second, so the run covers fresh and revisited rows.
        let sign = if step < steps / 2 { -1.0 } else { 1.0 };
        let event = ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(sign * delta))),
            modifiers,
            touch_phase: TouchPhase::Moved,
            source: Default::default(),
        };
        let t0 = Instant::now();
        if keys.is_empty() {
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        } else {
            window.dispatch_keystroke(keys[step as usize % keys.len()].clone(), cx);
        }
        let t1 = Instant::now();
        let arena = window.draw(cx);
        let t2 = Instant::now();
        arena.clear(cx);
        input.push(t1 - t0);
        draw.push(t2 - t1);
    }
    let totals: Vec<Duration> = (0..input.len()).map(|i| input[i] + draw[i]).collect();
    Ok(format!(
        "{steps} frames · UI thread p50 {} · p95 {} · max {} · mean input {} · draw {} · over 16 ms: {}",
        ms(percentile(&totals, 0.50)),
        ms(percentile(&totals, 0.95)),
        ms(percentile(&totals, 1.0)),
        ms(mean(&input)),
        ms(mean(&draw)),
        totals.iter().filter(|d| d.as_secs_f64() > 0.016).count(),
    ))
}

#[cfg(feature = "inspect")]
fn scroll_target(window: &Window, selector: Option<&str>) -> Result<Point<Pixels>, String> {
    match selector {
        Some(selector) => {
            let [x, y, w, h] = find(window, selector)?.bounds;
            Ok(point(px(x + w / 2.), px(y + h / 2.)))
        }
        None => Ok(window_centre(window)),
    }
}

#[cfg(not(feature = "inspect"))]
fn scroll_target(window: &Window, selector: Option<&str>) -> Result<Point<Pixels>, String> {
    match selector {
        Some(_) => Err("selectors need the `inspect` feature; omit it to scroll at the window centre".into()),
        None => Ok(window_centre(window)),
    }
}

fn window_centre(window: &Window) -> Point<Pixels> {
    let size = window.viewport_size();
    point(size.width / 2., size.height / 2.)
}

fn percentile(samples: &[Duration], q: f64) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    let index = (sorted.len().saturating_sub(1) as f64 * q).round() as usize;
    sorted.get(index).copied().unwrap_or_default()
}

fn mean(samples: &[Duration]) -> Duration {
    let Ok(n) = u32::try_from(samples.len()) else { return Duration::ZERO };
    if n == 0 {
        return Duration::ZERO;
    }
    samples.iter().sum::<Duration>() / n
}

fn ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1000.0)
}
