//! Stories for the L2 controls and the log view.

use gpui_kit::{InteractiveElement as _, IntoElement as _, TestSupportExt as _, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _};

use crate::controls::{Badge, Checkbox, EmptyState, FilterChip, Kbd, Radio, Segmented, StatusPill};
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
    fn longest(&self) -> usize {
        SAMPLE.iter().map(|(text, _)| text.len()).max().unwrap_or(0)
    }
}

pub fn stories() -> Stories {
    let mut stories = status_stories();
    stories.extend(vec![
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
            name: "overlays/dialog",
            render: |_, _| {
                use crate::button::Button;
                use crate::dialog::{self, DialogSpec, Verb};
                use crate::primitives::text;
                use crate::tokens::Text;
                vstack()
                    .gap(Space::S2)
                    .child(Button::new("open-dialog", "Open dialog").on_click(|_, window, cx| {
                        dialog::open(window, cx, |_, _| {
                            let mut spec = DialogSpec::new("Rename asset", text(Text::Body, "Names can't contain spaces."), Verb::new("Rename"), |window, cx| {
                                dialog::close(window, cx)
                            });
                            spec.subtitle = Some("ar_standard_mp".into());
                            spec
                        })
                    }))
                    .child(Button::new("open-blocked", "Open blocked dialog").on_click(|_, window, cx| {
                        dialog::open(window, cx, |_, _| {
                            let mut spec = DialogSpec::new("Publish update", text(Text::Body, "Uploads the zone to the Workshop."), Verb::new("Publish"), |_, _| {});
                            spec.blocked = Some("Fix 1 blocker first".into());
                            spec.error = Some("The last upload failed.".into());
                            spec
                        })
                    }))
                    .child(crate::flyout::FlyoutButton::new("story-flyout", "Filters").icon(crate::icon::Icon::Filter).width(240.).content(|_, _| {
                        text(Text::Body, "Only pills, a box that narrows the lists.").into_any_element()
                    }))
                    .child(
                        gpui_kit::div()
                            .id("tip-target")
                            .test_support()
                            .w(gpui_kit::px(120.))
                            .h(gpui_kit::px(24.))
                            .child("Hover for a tip")
                            .tooltip(|window, cx| crate::tooltip::view("Shown after a short delay.", window, cx)),
                    )
                    .into_any_element()
            },
        },
        Story {
            name: "controls/slider",
            render: |_, _| {
                use crate::slider::Slider;
                vstack()
                    .gap(Space::S4)
                    .child(Slider::new("frame", "Frame", 0., 120., 1., 36.))
                    .child(Slider::new("volume", "Volume", 0., 1., 0.05, 0.8))
                    .child(Slider::new("locked", "Speed", 0., 4., 0.25, 1.).disabled(true))
                    .into_any_element()
            },
        },
        Story {
            name: "controls/spin-box",
            render: |window, cx| {
                use crate::spinbox::SpinBox;
                window
                    .use_keyed_state("controls-spin-box", cx, |window, cx| {
                        SpinBox::new("Playback rate", window, cx).range(0.01, 5.).step(0.1).decimals(2).value(1.)
                    })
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
                            .gap(Space::S4)
                            .child(Checkbox::new("c5", "Select all", false).mixed().on_toggle(|_, _, _| {}))
                            .child(Checkbox::new("c6", "Off", false).mono().accessible_name("Do Not Damage Owner").on_toggle(|_, _, _| {}))
                            .child(Checkbox::new("c7", "On", true).mono().accessible_name("Explode On Impact").on_toggle(|_, _, _| {}))
                            .child(Checkbox::new("c8", "Loop", false).switch().on_toggle(|_, _, _| {}))
                            .child(Checkbox::new("c9", "Loop", true).switch().on_toggle(|_, _, _| {})),
                    )
                    .child(
                        hstack()
                            .gap(Space::S4)
                            .child(Radio::new("r1", "All", false).on_pick(|_, _| {}))
                            .child(Radio::new("r2", "All In Use", true).on_pick(|_, _| {}))
                            .child(Radio::new("r3", "All In Use Top", false).on_pick(|_, _| {})),
                    )
                    .child(
                        hstack()
                            .gap(Space::S2)
                            .child(Segmented::new("s1", "Compile mode", vec!["Ents".into(), "Full".into()], 1))
                            .child(Segmented::new("s2", "Light quality", vec!["Low".into(), "Medium".into(), "High".into()], 1).compact())
                            .child(Segmented::new("s3", "Links", vec!["Uses".into(), "Used by".into(), "Family".into()], 0).compact().counts(vec![1, 1, 0])),
                    )
                    // The editor's view tabs: a count takes the intent ink without moving its neighbours.
                    .child(
                        Segmented::new("s4", "Show", vec!["All".into(), "Changed".into(), "Problems".into(), "Unset".into()], 0)
                            .counts(vec![148, 3, 2, 0])
                            .intents(vec![None, Some(Intent::Caution), Some(Intent::Danger)])
                            .on_pick(|_, _, _| {}),
                    )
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
    ]);
    stories
}

/// The status pieces at rest: badges in every intent, filter chips off, on and empty, status pills, and keycaps alone,
/// composed by hand and as chords.
fn status_stories() -> Stories {
    vec![
        Story {
            name: "controls/status",
            render: |_, _| {
                vstack()
                    .gap(Space::S3)
                    .child(
                        hstack()
                            .gap(Space::S2)
                            .child(Badge::new("MAP"))
                            .child(Badge::new("MOD"))
                            .child(Badge::new("Published").intent(Intent::Accent))
                            .child(Badge::new("Changed").intent(Intent::Caution))
                            .child(Badge::new("Broken").intent(Intent::Danger))
                            .child(Badge::new("Linked").intent(Intent::Positive)),
                    )
                    .child(
                        hstack()
                            .gap(Space::S2)
                            .child(FilterChip::new("e", "2 errors", Intent::Danger).active(true).on_toggle(|_, _| {}))
                            .child(FilterChip::new("w", "3 warnings", Intent::Caution).on_toggle(|_, _| {}))
                            .child(FilterChip::new("i", "0 notes", Intent::Accent).faint(true).enabled(false))
                            .child(StatusPill::new("Game running", Intent::Positive))
                            .child(
                                StatusPill::new("Linking", Intent::Accent).action(
                                    crate::button::Button::new("pill-stop", "Stop")
                                        .kind(crate::button::ButtonKind::Ghost)
                                        .size(crate::tokens::ControlSize::Compact),
                                ),
                            ),
                    )
                    .child(
                        hstack()
                            .gap(Space::S4)
                            .child(Kbd::new("Ctrl B"))
                            .child(hstack().gap(Space::S0_5).child(Kbd::new("Ctrl")).child(Kbd::new("P")))
                            .child(Kbd::chord("Ctrl+Shift+P"))
                            .child(Kbd::chord("Ctrl+K Ctrl+S"))
                            .child(Kbd::chord("Esc")),
                    )
                    .into_any_element()
            },
        },
    ]
}
