//! crate: app
fn dialog() -> DialogSpec {
    DialogSpec::new("Delete the map?", body(), Verb::new("OK"), delete)
        .message("Oops, something went wrong!")
        .secondary("Browse...")
}
