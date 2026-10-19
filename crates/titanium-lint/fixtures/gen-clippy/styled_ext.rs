// A cut-down gpui-base styled.rs: StyledExt with a hand-written method and a local macro_rules.
macro_rules! font_weight {
    ($method:ident, $weight:ident) => {
        fn $method(self) -> Self {
            self.font_weight(gpui::FontWeight::$weight)
        }
    };
}

pub trait StyledExt: Styled + Sized {
    fn h_flex(self) -> Self { self }
    font_weight!(font_bold, BOLD);
}
