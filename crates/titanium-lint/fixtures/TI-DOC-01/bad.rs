//! crate: titanium
/// A small coloured count.
pub struct Badge {
    count: usize,
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        text(Text::Caption, self.count.to_string())
    }
}
