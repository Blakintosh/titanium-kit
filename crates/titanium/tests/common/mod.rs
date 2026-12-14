//! Shared by the window tests.
#![allow(dead_code)]

use std::future::Future as _;
use std::task::{Context, Poll, Waker};

use gpui_kit::{App, Task, TestAppContext};

/// Runs `open` (a `gpui_kit::open_window` or one of the kit's window openers) and hands back what it resolves to.
/// A window opens on a later turn of the loop, so the loop is run until it has.
pub fn opened<T: 'static>(cx: &mut TestAppContext, open: impl FnOnce(&mut App) -> Task<anyhow::Result<T>>) -> T {
    let opening = cx.update(open);
    cx.run_until_parked();
    let mut opening = std::pin::pin!(opening);
    let opened = match opening.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(opened) => Some(opened),
        Poll::Pending => None,
    };
    opened.expect("the window is open once the loop has run").expect("open test window")
}
