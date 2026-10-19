//! crate: app
impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        cx.notify();
        self.status.update(cx, |status, _| status.seen = true);
        text(Text::Body, self.label.clone())
    }
}
