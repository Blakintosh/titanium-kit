//! crate: app
// The verb says what happens, "…" is one character, and errors say what happened without exclaiming.
fn dialog() -> DialogSpec {
    DialogSpec::new("Delete the map?", body(), Verb::new("Delete map"), delete)
        .message("The map couldn't be deleted. Close it and try again.")
        .secondary("Browse…")
}
