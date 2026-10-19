//! crate: app
impl Render for ModList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut mods = self.mods.clone();
        mods.sort_by(|a, b| a.name.cmp(&b.name));
        let rows = mods.iter().map(|m| format!("{} ({})", m.name, m.size)).collect::<Vec<_>>();
        vstack().children(rows.into_iter().map(|row| text(Text::Body, row)))
    }
}
