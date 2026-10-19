//! crate: app
#[allow(clippy::disallowed_methods)]
fn swatch() -> Div {
    div().bg(rgb(0x202020))
}

#[allow(clippy::unwrap_used, reason = "stopgap: this moves into the kit")]
fn first(items: &[u32]) -> u32 {
    *items.first().unwrap()
}

fn rows(&self) -> impl IntoElement {
    // allow(TI-REN-03)
    vstack()
}
