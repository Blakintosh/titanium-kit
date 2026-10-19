//! crate: app
// An allow of a denied lint says why, and a stopgap says where the real fix is tracked. Disallowed GPUI APIs aren't
// allowed in app crates at all: the missing piece goes into Titanium.
#[allow(clippy::unwrap_used, reason = "stopgap (tracked in docs/rust/remaining.md#kit): the kit's list has no first()")]
fn first(items: &[u32]) -> u32 {
    *items.first().unwrap()
}

// allow: the panic is the debug-only check of what an unexpected failure does
#[allow(clippy::panic)]
fn crash() {
    panic!("test crash");
}

fn rows(&self) -> impl IntoElement {
    // allow(TI-REN-03): the list is capped at 8 rows by the caller
    vstack()
}
