//! crate: app
// Render reads what the entity already holds. The file is read on a task, and the result is stored when it lands.
impl Render for LogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        vstack()
            .child(text(Text::Mono, self.text.clone()))
            .child(Button::new("reload", "Reload").on_click(cx.listener(|this, _, _, cx| {
                let path = this.path.clone();
                this.load = Some(cx.spawn(async move |this, cx| {
                    let text = app_services::files::read(&path).await;
                    this.update(cx, |this, cx| {
                        this.text = text;
                        cx.notify();
                    })
                }));
            })))
    }
}
