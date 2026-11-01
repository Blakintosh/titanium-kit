//! Stories for the L2 controls and the log view.

use gpui_kit::{IntoElement as _, SharedString};

use crate::controls::{Badge, Checkbox, EmptyState, FilterChip, Kbd, Segmented, StatusPill};
use crate::logview::{LogSource, LogTone, LogView};
use crate::primitives::{hstack, panel, vstack};
use crate::story::{Stories, Story};
use crate::theme::{Intent, Surface};
use crate::tokens::Space;

struct SampleLog;

const SAMPLE: [(&str, Option<LogTone>); 8] = [
    ("Blackbird build · zm_castle_redux · Dev · Dragon", None),
    ("> cod2map64.exe -platform pc -loadFrom map_source\\zm\\zm_castle_redux.map zm_castle_redux", Some(LogTone::Accent)),
    ("BSP compiled in 41.2 s", Some(LogTone::Positive)),
    ("WARNING: image 'i_castle_banner_c' is 4096x4096 and not streamed", Some(LogTone::Caution)),
    ("ERROR: xmodel 'p7_zm_der_banner_torn' wasn't found in any GDT", Some(LogTone::Danger)),
    ("Linking zone zm_castle_redux", None),
    ("Wrote zone\\zm_castle_redux.ff (212.4 MB)", None),
    ("Link finished with 1 error and 1 warning", Some(LogTone::Positive)),
];

impl LogSource for SampleLog {
    fn row_count(&self) -> usize {
        SAMPLE.len()
    }
    fn row(&self, row: usize) -> Option<(usize, SharedString, Vec<(std::ops::Range<usize>, LogTone)>)> {
        let (text, tone) = SAMPLE.get(row)?;
        Some((row + 1, SharedString::from(*text), tone.map(|t| vec![(0..text.len(), t)]).unwrap_or_default()))
    }
    fn placeholder(&self) -> Option<SharedString> {
        None
    }
}

pub fn stories() -> Stories {
    vec![
        Story {
            name: "controls/selectable-text",
            render: |window, cx| {
                use crate::field::{TextField, TextInput};
                use crate::theme::Fg;
                use crate::tokens::Text;
                let crumb = window.use_keyed_state("selectable-crumb", cx, |window, cx| {
                    TextInput::new(window, cx).default_value("weapons / ar / mp")
                });
                let name = window.use_keyed_state("selectable-name", cx, |window, cx| {
                    TextInput::new(window, cx).default_value("ar_standard_mp_attachment_with_a_long_name")
                });
                vstack()
                    .gap(Space::S1)
                    .child(TextField::new(&crumb).selectable().style(Text::Caption).fg(Fg::Muted).accessible_name("Where this asset is"))
                    .child(TextField::new(&name).selectable().style(Text::Title).fg(Fg::Default).accessible_name("Asset name"))
                    .into_any_element()
            },
        },
        Story {
            name: "controls/text-entry",
            render: |window, cx| {
                use crate::field::{SearchField, TextField, TextInput};
                use crate::media::{AreaHeight, TextArea, text_area};
                use crate::tokens::Width;
                let name = window.use_keyed_state("entry-name", cx, |window, cx| TextInput::new(window, cx).default_value("ar_standard_mp"));
                let locked = window.use_keyed_state("entry-locked", cx, |window, cx| TextInput::new(window, cx).default_value("Dragon is linking"));
                let mono = window.use_keyed_state("entry-mono", cx, |window, cx| TextInput::new(window, cx).default_value("zm_castle_redux"));
                let empty = window.use_keyed_state("entry-search-empty", cx, |window, cx| TextInput::new(window, cx).placeholder("Search assets"));
                let found = window.use_keyed_state("entry-search-text", cx, |window, cx| TextInput::new(window, cx).default_value("castle"));
                let notes = window.use_keyed_state("entry-notes", cx, |window, cx| {
                    text_area("Release notes", window, cx).default_value("Fixed the banner model.
Added the courtyard.")
                });
                let blank = window.use_keyed_state("entry-notes-blank", cx, |window, cx| text_area("Release notes", window, cx));
                vstack()
                    .gap(Space::S3)
                    .child(TextField::new(&name).accessible_name("Asset name"))
                    .child(TextField::new(&locked).locked(true).accessible_name("Status"))
                    .child(TextField::new(&mono).mono().accessible_name("Map"))
                    .child(SearchField::new(&empty).shortcut("Ctrl F").width(Width::FieldMedium))
                    .child(SearchField::new(&found).width(Width::FieldMedium))
                    .child(TextArea::new(&notes, AreaHeight::Short))
                    .child(TextArea::new(&blank, AreaHeight::Short).locked(true))
                    .into_any_element()
            },
        },
        Story {
            name: "controls/selection",
            render: |_, _| {
                vstack()
                    .gap(Space::S3)
                    .child(
                        hstack()
                            .gap(Space::S4)
                            .child(Checkbox::new("c1", "Compile", true))
                            .child(Checkbox::new("c2", "Light", false))
                            .child(Checkbox::new("c3", "zm_mod", true).mono())
                            .child(Checkbox::new("c4", "Link", true).disabled("Dragon is missing")),
                    )
                    .child(
                        hstack()
                            .gap(Space::S2)
                            .child(Segmented::new("s1", "Compile mode", vec!["Ents".into(), "Full".into()], 1))
                            .child(Segmented::new("s2", "Light quality", vec!["Low".into(), "Medium".into(), "High".into()], 1).compact())
                            .child(Segmented::new("s3", "Links", vec!["Uses".into(), "Used by".into(), "Family".into()], 0).compact().counts(vec![1, 1, 0])),
                    )
                    .into_any_element()
            },
        },
        Story {
            name: "controls/status",
            render: |_, _| {
                hstack()
                    .gap(Space::S2)
                    .child(Badge::new("MAP"))
                    .child(Badge::new("MOD"))
                    .child(Badge::new("Published").intent(Intent::Accent))
                    .child(FilterChip::new("e", "2 errors", Intent::Danger).active(true))
                    .child(FilterChip::new("w", "3 warnings", Intent::Caution))
                    .child(StatusPill::new("Game running", Intent::Positive))
                    .child(Kbd::new("Ctrl B"))
                    .into_any_element()
            },
        },
        Story {
            name: "controls/empty-state",
            render: |_, _| {
                panel(Surface::Card)
                    .fill()
                    .child(
                        EmptyState::new("empty", "Blackbird needs your Black Ops III folder")
                            .message("It wasn't in your Steam libraries. Point Blackbird at the folder with BlackOps3.exe."),
                    )
                    .into_any_element()
            },
        },
        Story {
            name: "log/sample",
            render: |window, cx| {
                let source = window.use_keyed_state("sample-log", cx, |_, _| SampleLog);
                let scroll = window.use_keyed_state("sample-log-scroll", cx, |_, _| gpui_kit::UniformListScrollHandle::new());
                let scroll = scroll.read(cx).clone();
                panel(Surface::Card).id("log-card").fill().child(LogView::new("log", &source, &scroll)).into_any_element()
            },
        },
    ]
}
