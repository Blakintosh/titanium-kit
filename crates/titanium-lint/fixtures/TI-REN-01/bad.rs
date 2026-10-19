//! crate: app
impl Render for LogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lines = self.shared.lock().clone();
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        let status = app_services::build::status(&self.map);
        vstack().child(text(Text::Mono, text)).children(lines)
    }
}
