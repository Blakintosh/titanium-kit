//! crate: app
// Sentence case: only the first word and proper nouns (titanium-lint.toml's [lint] proper-nouns) keep a capital.
// Acronyms such as GDT, and quoted names, keep theirs too.
fn toolbar() -> impl IntoElement {
    hstack()
        .child(Button::new("build", "Build map"))
        .child(IconButton::new("open", Icon::Folder, "Open mods folder").tooltip("Show the folder in Windows"))
        .child(Button::new("publish", "Publish to Workshop").tooltip("Upload the GDT to Black Ops III's Workshop"))
        .child(EmptyState::new("No mods yet"))
}
