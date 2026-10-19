//! crate: app
// The entity keeps the rows sorted and formatted when the mods change, so render allocates nothing per item.
impl Render for ModList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        vstack().children(self.rows.iter().map(|row| text(Text::Body, row.clone())))
    }
}

impl ModList {
    fn set_mods(&mut self, mut mods: Vec<Mod>, cx: &mut Context<Self>) {
        mods.sort_by(|a, b| a.name.cmp(&b.name));
        self.rows = mods.iter().map(|m| format!("{} ({})", m.name, m.size)).collect();
        cx.notify();
    }
}
