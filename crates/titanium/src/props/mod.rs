//! The asset editor's property editing: [`PropertyRow`] and the value editors that go in its slot
//! ([`ScrubNumber`], [`ChoiceField`], [`RefField`], [`ColorSwatch`], [`LineListEditor`]), and [`KeyMatrix`] for a
//! section whose keys are a grid.
//!
//! The editors are entities the app owns (`cx.new(|cx| ScrubNumber::new(…))`), because they keep state between
//! frames (typing, a scrub in progress, an open list). They never write a value themselves: they emit events, the
//! app applies them to the record (undo, validation, formatting) and sets the result back.

mod card;
mod choice;
mod chooser;
mod color;
mod completer;
mod line_list;
mod line_summary;
mod matrix;
mod path;
pub(crate) mod popup;
mod record_table;
mod reference;
mod row;
mod scrub;
mod section;
mod slots;
mod suggest;

pub use card::{CardRow, FieldGroup, FlagCell, FlagGrid, SectionCard, SectionEdge, SectionSlice};
pub use choice::{ChoiceEvent, ChoiceField, ChoiceOption};
pub use chooser::{ChooserEvent, ChooserSlider, ColorChooser, HslEvent, Hsl, Hsv255, SwatchEvent, SwatchRow, channel};
pub use color::{ColorEvent, ColorSwatch, RecentColors, Hsv};
pub use completer::{Completer, CompleterEvent, CompleterRules, MatchMode};
pub use line_list::{ItemCheck, ItemChecker, ItemEditor, LineItem, LineListEditor, LineListEvent, LineListOpen};
pub use line_summary::{LineSummary, LineSummaryEvent};
pub use matrix::{KeyMatrix, MatrixCell, MatrixCellState};
pub use path::{Browse, PathEvent, PathField, collapse_separators, trim_front};
pub use record_table::{RecordAction, RecordColumn, RecordKey, RecordRow, RecordTable};
pub use reference::{RefEvent, RefField, RefQuery, RefSource, RefSuggestion};
pub use row::{LabelColumn, PropertyRow};
pub(crate) use section::stories as form_stories;
pub use section::{CollapsibleHeader, FormSubheading, RAIL_ITEM_WIDTH, RailItem, SectionHeading};
pub use scrub::{Ladder, Scrub, ScrubEvent, ScrubNumber, ScrubSpeed, ladder_value};
pub use slots::{Slot, SlotEvent, SlotList};
pub use suggest::{SuggestEvent, SuggestField, SuggestSource, Suggested};

use gpui_kit::{AnyView, App, SharedString, Window};

/// A text tooltip, built when it shows.
pub(crate) fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| crate::tooltip::view(text.clone(), window, cx)
}

/// The hover group a [`PropertyRow`] names itself. An editor in the row's slot styles itself with
/// `.group_hover(ROW_GROUP, …)`, so its quiet chrome (a field's hairline, a number's steppers) comes up when the
/// pointer is anywhere on the row, not only on the field.
pub(crate) const ROW_GROUP: &str = "titanium-property-row";

/// Below this width a field drops its buttons (− +, ▾ →): the value needs the room, and the keys still work.
pub(crate) const BUTTONS_MIN_WIDTH: f32 = 120.;

/// A Kit input dressed as a data field: mono at the data size, `height` tall.
pub(crate) fn mono_input(input: crate::textbox::TextBox, height: gpui_kit::Pixels) -> crate::textbox::TextBox {
    use gpui_kit::Styled as _;
    let (size, line, _, face) = crate::tokens::Text::Mono.metrics();
    // `Input::h` is its own (multi-line) method; the style's height is `Styled::h`.
    gpui_kit::Styled::h(input.font_family(face.family()).text_size(size).line_height(line), height)
}

/// The height every value editor draws at, inside a 32 px row.
pub(crate) fn field_height() -> gpui_kit::Pixels {
    crate::tokens::ControlSize::Default.height()
}
