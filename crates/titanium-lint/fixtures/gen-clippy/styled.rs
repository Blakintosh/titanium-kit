// A cut-down gpui-pre styled.rs: hand-written methods and the macro calls that write the rest.
pub trait Styled: Sized {
    fn style(&mut self) -> &mut StyleRefinement;
    gpui_macros::style_helpers!();
    gpui_macros::visibility_style_methods!();
    gpui_macros::padding_style_methods!();
    gpui_macros::border_style_methods!();
    fn bg<F>(mut self, fill: F) -> Self { self }
}
