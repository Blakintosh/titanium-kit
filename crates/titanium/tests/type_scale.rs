//! The type scale follows the BO3 Mod Tools brand (Datum D-015): Public Sans for text, Source Code Pro for data, on the
//! brand's steps. Every size is a whole pixel, so DirectWrite hints each stem and baseline to the grid (a fractional
//! size blurs its horizontals at 100% scale), and each style keeps its step's own line height.

use titanium::prelude::Text;

/// The faces' own x-heights (OS/2 sxHeight over units per em).
const PUBLIC_SANS: f32 = 1034. / 2000.;
const SOURCE_CODE_PRO: f32 = 486. / 1000.;

/// (style, size, line height, mono)
const SCALE: [(Text, f32, f32, bool); 11] = [
    (Text::Micro, 11., 14., false),
    (Text::Caption, 12., 16., false),
    (Text::Body, 13., 18., false),
    (Text::BodyStrong, 13., 18., false),
    (Text::Subhead, 15., 20., false),
    (Text::SectionHeading, 15., 20., false),
    (Text::Title, 18., 24., false),
    (Text::Display, 22., 28., false),
    (Text::Overline, 11., 14., true),
    (Text::Mono, 13., 18., true),
    (Text::MonoSmall, 12., 16., true),
];

#[test]
fn every_style_is_a_whole_pixel_on_the_brand_steps() {
    for (style, size, line, mono) in SCALE {
        assert_eq!(style.size_px(), size, "{style:?}: size");
        assert_eq!(style.size_px().fract(), 0., "{style:?} is set on a whole pixel");
        assert_eq!(style.line_px(), line, "{style:?}: line height");
        assert_eq!(style.line_px().fract(), 0., "{style:?}: the line is a whole pixel");
        assert_eq!(style.family(), if mono { "Source Code Pro" } else { "Public Sans" }, "{style:?}: face");
    }
}

/// A value in the data face beside its label in the text face: the two x-heights stay within a tenth of each other, so
/// neither reads as a different size on the line they share.
#[test]
fn text_and_code_share_an_x_height_and_a_line() {
    for (text, code) in [(Text::Body, Text::Mono), (Text::Caption, Text::MonoSmall)] {
        let a = text.size_px() * PUBLIC_SANS;
        let b = code.size_px() * SOURCE_CODE_PRO;
        assert!((a - b).abs() / a < 0.1, "{text:?} x-height {a:.2}, {code:?} {b:.2}");
        assert_eq!(text.line_px(), code.line_px(), "{text:?} and {code:?} share a line");
    }
}
