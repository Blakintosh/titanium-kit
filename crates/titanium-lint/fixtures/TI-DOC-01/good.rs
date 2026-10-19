//! crate: titanium
/// A small count beside a label, such as unread errors on a tab.
///
/// # Use when
/// A number needs to sit beside a label without its own row.
///
/// # Don't use when
/// The count is the content: use `text(Text::Body, ..)` in the row instead.
///
/// # Example
/// ```ignore
/// Tab::new("errors", "Errors").badge(Badge::new(3))
/// ```
pub struct Badge {
    count: usize,
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        text(Text::Caption, self.count.to_string())
    }
}

pub fn stories() -> Stories {
    vec![Story { name: "badge/three", render: |_, _| Badge { count: 3 }.into_any_element() }]
}
