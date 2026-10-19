//! crate: app
fn toolbar() -> impl IntoElement {
    hstack()
        .child(Button::new("build", "Build Map"))
        .child(IconButton::new("open", Icon::Folder, "Open Mods Folder").tooltip("Open The Folder In Explorer"))
        .child(EmptyState::new("no mods yet"))
}
