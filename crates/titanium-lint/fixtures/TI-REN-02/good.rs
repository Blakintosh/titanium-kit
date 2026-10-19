//! crate: app
// State changes in handlers and tasks; they notify. Render only reads.
impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        hstack().child(text(Text::Body, self.label.clone())).child(
            Button::new("add", "Add one").on_click(cx.listener(|this, _, _, cx| {
                this.count += 1;
                cx.notify();
            })),
        )
    }
}
