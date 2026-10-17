//! The GPUI side of a viewport: the element that leaves the hole, carries the input and reports placement.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    App, Bounds, DispatchPhase, FocusHandle, Hitbox, HitboxBehavior, InteractiveElement as _,
    IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, RenderOnce, ScrollWheelEvent, Styled as _,
    Window, canvas, div, px,
};

use crate::host::{HandleInner, Placement, Rect, ViewportHandle, ViewportHost, WindowInfo};

/// What happened over a viewport. Positions are logical pixels from the viewport's top-left.
#[derive(Clone, Debug)]
pub struct ViewportInput {
    pub kind: ViewportInputKind,
    pub position: Point<Pixels>,
    pub modifiers: Modifiers,
}

#[derive(Clone, Debug)]
pub enum ViewportInputKind {
    /// A button went down over the viewport; a drag follows the pointer until it is released, even outside.
    Down {
        button: MouseButton,
        click_count: usize,
    },
    /// The pointer moved: during a drag (`dragging` = the button that started it), or hovering.
    Move {
        delta: Point<Pixels>,
        dragging: Option<MouseButton>,
    },
    /// The drag's button was released, or the drag ended because no button is down any more.
    Up { button: MouseButton },
    /// The wheel over the viewport: `lines` notches (positive = away from the user), `pixels` for precise devices.
    Wheel { lines: f32, pixels: Point<Pixels> },
    /// A key, while the viewport's focus handle is focused.
    Key(KeyDownEvent),
}

type InputHandler = Rc<dyn Fn(&ViewportInput, &mut Window, &mut App)>;
type Emit = Rc<dyn Fn(ViewportInput, &mut Window, &mut App)>;

/// The element showing a viewport: it fills its parent, leaves a hole in the UI there, and passes the input to
/// [`Viewport::on_input`]. Overlays drawn over it should `occlude()` so their clicks don't reach it.
#[derive(IntoElement)]
pub struct Viewport {
    inner: Arc<HandleInner>,
    on_input: Option<InputHandler>,
    focus: Option<FocusHandle>,
}

/// The element for `handle` (see [`Viewport`]).
pub fn viewport<R: crate::Renderer>(handle: &ViewportHandle<R>) -> Viewport {
    Viewport {
        inner: handle.inner.clone(),
        on_input: None,
        focus: None,
    }
}

impl Viewport {
    /// Called with every pointer, wheel and key event over the viewport (camera control is the app's).
    pub fn on_input(mut self, f: impl Fn(&ViewportInput, &mut Window, &mut App) + 'static) -> Self {
        self.on_input = Some(Rc::new(f));
        self
    }

    /// Focus this handle on a press, and deliver key events while it is focused.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }
}

fn hwnd_of(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

fn to_physical(b: Bounds<Pixels>, scale: f32) -> Rect {
    let x0 = (f32::from(b.origin.x) * scale).round() as i32;
    let y0 = (f32::from(b.origin.y) * scale).round() as i32;
    let x1 = (f32::from(b.origin.x + b.size.width) * scale).round() as i32;
    let y1 = (f32::from(b.origin.y + b.size.height) * scale).round() as i32;
    Rect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0) as u32,
        h: (y1 - y0).max(0) as u32,
    }
}

fn rgba(c: gpui_kit::Hsla) -> [f32; 4] {
    let r = gpui_kit::Rgba::from(c);
    [r.r, r.g, r.b, r.a]
}

/// Installs the window's frame listener for this host once: each frame says which viewports it showed.
fn listen(host: &ViewportHost, hwnd: isize, window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    {
        let mut listening = host
            .shared
            .listening
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !listening.insert(id) {
            return;
        }
    }
    let frame_host = host.clone();
    titanium::holes::on_frame(window, cx, move |frame, _, _| {
        let shown: Vec<u64> = frame.holes.iter().map(|h| h.key).collect();
        let size = (
            (f32::from(frame.window_size.width) * frame.scale).ceil() as u32,
            (f32::from(frame.window_size.height) * frame.scale).ceil() as u32,
        );
        frame_host.window_frame(
            hwnd,
            &shown,
            WindowInfo {
                base: rgba(frame.base),
                size,
            },
        );
    });
    let closed_host = host.clone();
    cx.on_window_closed(move |_, closed| {
        if closed == id {
            closed_host.window_closed(hwnd);
            closed_host
                .shared
                .listening
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&id);
        }
    })
    .detach();
}

impl RenderOnce for Viewport {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Viewport {
            inner,
            on_input,
            focus,
        } = self;
        let vid = inner.id as usize;
        let emit = move |input: ViewportInput, window: &mut Window, cx: &mut App| {
            if let Some(f) = &on_input {
                f(&input, window, cx);
            }
        };
        let emit: Emit = Rc::new(emit);
        let key_emit = emit.clone();
        let paint_focus = focus.clone();
        let surface = canvas(
            {
                let inner = inner.clone();
                move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                    let host = ViewportHost {
                        shared: inner.shared.clone(),
                    };
                    let hwnd = hwnd_of(window);
                    let scale = window.scale_factor();
                    if hwnd != 0
                        && let Some(clipped) = titanium::holes::punch(window, cx, inner.id, bounds)
                    {
                        listen(&host, hwnd, window, cx);
                        inner.place(Placement {
                            hwnd,
                            rect: to_physical(bounds, scale),
                            clip: to_physical(clipped, scale),
                            scale,
                        });
                    }
                    window.insert_hitbox(bounds, HitboxBehavior::Normal)
                }
            },
            move |bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, _: &mut App| {
                listen_mouse(
                    window,
                    &inner,
                    &emit,
                    &hitbox,
                    paint_focus.as_ref(),
                    bounds.origin,
                );
            },
        )
        .size_full();
        let mut root = div().id(("viewport", vid)).size_full().child(surface);
        if let Some(f) = &focus {
            root = root
                .track_focus(f)
                .on_key_down(move |e: &KeyDownEvent, window, cx| {
                    key_emit(
                        ViewportInput {
                            kind: ViewportInputKind::Key(e.clone()),
                            position: Point::default(),
                            modifiers: e.keystroke.modifiers,
                        },
                        window,
                        cx,
                    );
                });
        }
        root
    }
}

/// The pointer listeners of one frame: a press over the viewport starts a drag that follows the pointer anywhere until
/// released; the wheel counts only over it.
fn listen_mouse(
    window: &mut Window,
    inner: &Arc<HandleInner>,
    emit: &Emit,
    hitbox: &Hitbox,
    focus: Option<&FocusHandle>,
    origin: Point<Pixels>,
) {
    let paint_focus = focus.cloned();
    let (inner, emit, hitbox) = (inner.clone(), emit.clone(), hitbox.clone());
    {
        let (inner, emit, hitbox, focus) = (
            inner.clone(),
            emit.clone(),
            hitbox.clone(),
            paint_focus.clone(),
        );
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                return;
            }
            if let Some(f) = &focus {
                window.focus(f, cx);
            }
            *inner
                .drag
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((e.button, e.position));
            emit(
                ViewportInput {
                    kind: ViewportInputKind::Down {
                        button: e.button,
                        click_count: e.click_count,
                    },
                    position: e.position - origin,
                    modifiers: e.modifiers,
                },
                window,
                cx,
            );
        });
    }
    {
        let (inner, emit, hitbox) = (inner.clone(), emit.clone(), hitbox.clone());
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let drag = *inner
                .drag
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match drag {
                Some((button, last)) => {
                    if e.pressed_button.is_none() {
                        // The release went elsewhere (another window took the mouse): the drag is over.
                        *inner
                            .drag
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                        let input = ViewportInput {
                            kind: ViewportInputKind::Up { button },
                            position: e.position - origin,
                            modifiers: e.modifiers,
                        };
                        emit(input, window, cx);
                        return;
                    }
                    *inner
                        .drag
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        Some((button, e.position));
                    let input = ViewportInput {
                        kind: ViewportInputKind::Move {
                            delta: e.position - last,
                            dragging: Some(button),
                        },
                        position: e.position - origin,
                        modifiers: e.modifiers,
                    };
                    emit(input, window, cx);
                }
                None if hitbox.is_hovered(window) => {
                    let input = ViewportInput {
                        kind: ViewportInputKind::Move {
                            delta: Point::default(),
                            dragging: None,
                        },
                        position: e.position - origin,
                        modifiers: e.modifiers,
                    };
                    emit(input, window, cx);
                }
                None => {}
            }
        });
    }
    {
        let (inner, emit) = (inner.clone(), emit.clone());
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let drag = inner
                .drag
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some((button, _)) = drag {
                let input = ViewportInput {
                    kind: ViewportInputKind::Up { button },
                    position: e.position - origin,
                    modifiers: e.modifiers,
                };
                emit(input, window, cx);
            }
        });
    }
    {
        let emit = emit.clone();
        window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                return;
            }
            let pixels = e.delta.pixel_delta(px(20.));
            let lines = f32::from(pixels.y) / 20.;
            let input = ViewportInput {
                kind: ViewportInputKind::Wheel { lines, pixels },
                position: e.position - origin,
                modifiers: e.modifiers,
            };
            emit(input, window, cx);
        });
    }
}

/// The raw `HWND` of `window` (0 when it has none), for Win32 calls about the window itself.
pub fn window_hwnd(window: &Window) -> isize {
    hwnd_of(window)
}
