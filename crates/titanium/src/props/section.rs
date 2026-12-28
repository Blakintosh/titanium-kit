//! The form's structure: category headings, group labels, the section rail and the folding section header.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use gpui_kit::prelude::FluentBuilder as _;

use crate::controls::Dot;
use crate::focus::{Control as _, FocusRing as _};
use crate::icon::Icon;
use crate::primitives::text;
use crate::theme::{Fg, Intent, Theme};
use crate::tokens::{Radius, Space, Text};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The room under a section heading's title, above its 1 px foot rim (8 px with the rim).
const HEADING_FOOT: f32 = 7.;

/// A category heading in the property form: 15 px semibold in full ink, a quiet hairline above it (except the first)
/// with more room before the hairline than after it, and a fainter rim under the title, so a new category reads as a
/// band its rows hang from without shouting. `detail` is a small dim mono note at the
/// right ("1 changed"); `actions` sit beside the title. It keeps to the rows' measure (`PropertyRow::MEASURE`): its
/// hairline stops where their highlight does. 57 px tall, 32 as the first (a virtual list may count on it).
///
/// # Use when
/// The first line of a category of `PropertyRow`s.
/// # Don't use when
/// A group inside a category: use [`FormSubheading`]. A section that folds: give it [`SectionHeading::fold`]
/// (the same heading, with a chevron after the title), or use [`CollapsibleHeader`] for the compact folding row.
/// # Example
/// ```ignore
/// SectionHeading::new("Ammo Options").first(i == 0).detail("1 changed").fold(("fold", i), open, toggle)
/// ```
#[derive(IntoElement)]
pub struct SectionHeading {
    title: SharedString,
    tip: Option<SharedString>,
    detail: Option<SharedString>,
    first: bool,
    boxed: bool,
    actions: Vec<AnyElement>,
    fold: Option<(ElementId, bool, Handler)>,
}

/// A boxed heading's height: a `SectionCard`'s header bar (10 + 20 + 10).
const BOXED_HEIGHT: f32 = 40.;

impl SectionHeading {
    pub fn new(title: impl Into<SharedString>) -> Self {
        SectionHeading { title: title.into(), tip: None, detail: None, first: false, boxed: false, actions: Vec::new(), fold: None }
    }
    /// The heading row of a boxed section (a `SectionSlice` at `SectionEdge::Head` or `Solo`): a card's header bar,
    /// 40 px tall, its title 16 px in (on the labels' edge of the rows in the box), with no hairline and no foot rim
    /// (the slice draws the box and the divider). `first` makes no difference to it.
    pub fn boxed(mut self) -> Self {
        self.boxed = true;
        self
    }
    /// The first heading of the form: no hairline and less room above.
    pub fn first(mut self, first: bool) -> Self {
        self.first = first;
        self
    }
    /// Small dim mono text at the right end ("1 changed"). Empty leaves it out.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        let detail = detail.into();
        self.detail = (!detail.is_empty()).then_some(detail);
        self
    }
    /// A tooltip on the title.
    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }
    /// A tag or button beside the title, before the detail (an extension's id, its export button).
    pub fn actions(mut self, element: impl IntoElement) -> Self {
        self.actions.push(element.into_any_element());
        self
    }
    /// Folds from its title: a chevron after it (down open, right folded), and a click, Enter or Space on the title
    /// calls `on_toggle`. The heading keeps its look; the caller hides the rows while it is folded.
    pub fn fold(mut self, id: impl Into<ElementId>, open: bool, on_toggle: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.fold = Some((id.into(), open, Rc::new(on_toggle)));
        self
    }
}

impl RenderOnce for SectionHeading {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let mut title = text(Text::SectionHeading, self.title.clone());
        if let Some(tip) = self.tip {
            title = title.tooltip(tip);
        }
        let title = match self.fold {
            None => title.into_any_element(),
            Some((id, open, handler)) => {
                let focus = crate::focus::handle(&id, true, window, cx);
                let chevron = if open { Icon::ChevronDown.xsmall() } else { Icon::ChevronRight.xsmall() };
                let key = handler.clone();
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(self.title.clone())
                    .aria_expanded(open)
                    .when(self.boxed, |s| s.min_h(Space::S6.px()))
                    .track_focus(&focus)
                    .focus_ring(cx)
                    .rounded(Radius::Sm.px())
                    .flex()
                    .items_center()
                    .gap(Space::S1_5.px())
                    .cursor_pointer()
                    .child(title)
                    .child(chevron_box(chevron, p.muted))
                    .on_click(move |_, window, cx| handler(window, cx))
                    .on_key_down(move |event, window, cx| {
                        if crate::focus::is_press(event, &["enter", "space"]) {
                            key(window, cx);
                        }
                    })
                    .control(false)
                    .into_any_element()
            }
        };
        if self.boxed {
            return div()
                .id("section-heading")
                .role(Role::Heading)
                .aria_label(self.title)
                .test_support()
                .w_full()
                .h(px(BOXED_HEIGHT))
                .flex()
                .items_center()
                .gap(Space::S2.px())
                .px(Space::S4.px())
                .child(div().min_w_0().child(title))
                .children(self.actions)
                .child(div().flex_1())
                .children(self.detail.map(|d| div().flex_none().child(text(Text::MonoSmall, d).fg(Fg::Subtle))));
        }
        // The heading keeps to the rows' measure, inset as their highlight is, so its hairline and its detail end where
        // the rows do and its title starts on the labels' edge (4 px of inset and 8 of padding: the labels' 12).
        // The break sits closer to the heading it opens than to the rows it ends (16 above the hairline, 12 under it),
        // and a fainter rim under the title closes the heading into a band its rows hang from. The heights are the old
        // ones: 16 + 1 + 12 + 20 + 7 + 1 = 57, and 4 + 20 + 7 + 1 = 32 as the first.
        let row = div()
            .w_full()
            .max_w(px(super::PropertyRow::MEASURE - 2. * f32::from(Space::S1.px())))
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .px(Space::S2.px())
            .pb(px(HEADING_FOOT))
            .pt(if self.first { Space::S1.px() } else { Space::S3.px() })
            .border_b_1()
            .border_color(crate::elevation::pane_rim(cx))
            .child(title)
            .children(self.actions)
            .child(div().flex_1())
            .children(self.detail.map(|d| text(Text::MonoSmall, d).fg(Fg::Subtle)));
        // The section's hairline is drawn as a line of its own over the band (one element has one border colour), in
        // the 1 px the outer padding keeps for it.
        let rule = (!self.first).then(|| div().absolute().left_0().right_0().top(px(-1.)).h(px(1.)).bg(p.border.hsla()));
        let row = row.relative().children(rule);
        div()
            .id("section-heading")
            .role(Role::Heading)
            .aria_label(self.title)
            .test_support()
            .w_full()
            .px(Space::S1.px())
            .pt(if self.first { Space::S0.px() } else { Space::S4.px() + px(1.) })
            .child(row)
    }
}

/// A small uppercase dim label for a group inside a category ("OPTIC 1"), with a faint hairline running on from it to
/// the rows' measure. Its text starts at the label column's left edge, the same as the field labels under it. (GPUI has no letter spacing, so the caps carry the look.) The
/// room above it is wider than below, so it reads as the head of the rows under it, not the tail of the ones above.
///
/// # Use when
/// A group of rows inside one category ("Optic 1" under "Sights").
/// # Don't use when
/// A category of its own: use [`SectionHeading`]. A label for one row: the row's own label.
/// # Example
/// ```ignore
/// FormSubheading::new("Optic 1")
/// ```
#[derive(IntoElement)]
pub struct FormSubheading {
    label: SharedString,
}

impl FormSubheading {
    pub fn new(label: impl Into<SharedString>) -> Self {
        FormSubheading { label: label.into() }
    }
}

impl RenderOnce for FormSubheading {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // A hairline runs on from the caps to the rows' measure, so the group's head reads as the lid of the rows under
        // it. It is centred on the caps' line: the heading is as tall as before.
        div()
            .w_full()
            .max_w(px(super::PropertyRow::MEASURE))
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .px(Space::S3.px())
            .pt(Space::S5.px())
            .pb(Space::S1.px())
            .child(div().flex_initial().min_w_0().child(text(Text::Overline, self.label.to_uppercase()).fg(Fg::Subtle).truncate()))
            .child(div().flex_1().min_w(Space::S4.px()).h(px(1.)).bg(crate::elevation::pane_rim(cx)))
    }
}

/// How wide a [`RailItem`] is inside a `Width::SectionRail` column with `Space::S2` padding.
pub const RAIL_ITEM_WIDTH: f32 = 212. - 16.;

const RAIL_PAD_LEFT: f32 = 12.;
const RAIL_PAD_RIGHT: f32 = 8.;
/// The fixed right-hand slot of a rail item: a count pill never sits over the name, and the name's room is the same
/// whether there is one or not. Room for three digits.
const RAIL_SLOT: f32 = 28.;
const RAIL_GAP: f32 = 6.;
/// How far the selected item's accent edge stops short of its top and bottom.
const RAIL_BAR_INSET: f32 = 7.;
/// An unselected item's hover: a whisper of the hover surface the selected one wears in full.
const RAIL_HOVER_ALPHA: f32 = 0.55;
/// The count pill's tint of its intent.
const PILL_TINT: f32 = 0.14;

/// One entry of the section rail: 30 px tall, 12 px in from the left, the name truncating before a fixed right slot
/// that holds the count of changes or problems as a small tinted pill. A name that doesn't fit shows in full in a
/// tooltip. The selected entry is lifted (the hover surface inside a hairline rim, a 2 px accent edge, the name in
/// full ink and a step heavier); the others are quiet until the pointer comes.
///
/// # Use when
/// The list of categories beside a form (in a `Width::SectionRail` column with `Space::S2` padding).
/// # Don't use when
/// A list of things that open: use `ListRow`.
/// # Example
/// ```ignore
/// RailItem::new(("section", s), "Damage").selected(current == Some(s)).changes(Some("3 changes".into())).on_click(pick)
/// ```
#[derive(IntoElement)]
pub struct RailItem {
    id: ElementId,
    name: SharedString,
    selected: bool,
    dimmed: bool,
    changes: Option<SharedString>,
    problems: Option<SharedString>,
    width: f32,
    on_click: Option<Handler>,
}

impl RailItem {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        RailItem {
            id: id.into(),
            name: name.into(),
            selected: false,
            dimmed: false,
            changes: None,
            problems: None,
            width: RAIL_ITEM_WIDTH,
            on_click: None,
        }
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Nothing to show in this section right now: the name goes quiet.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
    /// The section has changes: the pill shows the label's leading count, the label is its tooltip ("2 changes").
    /// `None` for none.
    pub fn changes(mut self, label: Option<SharedString>) -> Self {
        self.changes = label;
        self
    }
    /// The section has problems, as [`Self::changes`] ("1 problem"). Rose wins the one slot over amber.
    pub fn problems(mut self, label: Option<SharedString>) -> Self {
        self.problems = label;
        self
    }
    /// The item's width when the rail isn't the default 212 px column.
    pub fn width_px(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// The count pill in a rail item's slot: the count in tabular mono on a quiet tint of its intent ("3" for "3 changes"),
/// the whole label as its tooltip and accessible name. A label that doesn't start with a number gets a dot instead.
fn count_pill(id: &'static str, intent: Intent, label: SharedString, forced: bool, cx: &App) -> AnyElement {
    let digits = label.find(|c: char| !c.is_ascii_digit()).unwrap_or(label.len());
    if digits == 0 {
        return Dot::new(id, intent, label).into_any_element();
    }
    let p = Theme::get(cx).palette;
    let ink = p.intent(intent);
    let count = SharedString::from(label[..digits].to_owned());
    let (size, line, _, mono) = Text::MonoSmall.metrics();
    let tip = label.clone();
    let pill = div()
        .id(id)
        .role(Role::Image)
        .aria_label(label)
        .test_support()
        .flex_none()
        .h(px(16.))
        .min_w(px(16.))
        .px(Space::S1.px())
        .flex()
        .items_center()
        .justify_center()
        .rounded(Radius::Xs.px())
        .font_family(mono.family())
        .text_size(size)
        .line_height(line)
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(ink.hsla())
        .tooltip(super::tip(tip))
        .child(count);
    // A contrast theme has no tints: the pill is an outline in its intent's colour.
    let pill = if forced { pill.border_1().border_color(ink.hsla()) } else { pill.bg(ink.with_alpha(PILL_TINT).hsla()) };
    pill.into_any_element()
}

/// The fold chevron in a fixed 16 px square, so the title never moves as it turns from right to down.
pub(super) fn chevron_box(chevron: impl IntoElement, ink: crate::color::Oklch) -> impl IntoElement {
    div().flex_none().size(px(16.)).flex().items_center().justify_center().text_color(ink.hsla()).child(chevron)
}

/// A whisper of fill under the pointer, except under a contrast theme (no tints there).
trait WhenHoverFill: gpui_kit::InteractiveElement + gpui_kit::Styled + Sized {
    fn when_hover_fill(self, fill: bool, color: gpui_kit::Hsla) -> Self {
        if fill { self.hover(move |s| s.bg(color)) } else { self }
    }
}

impl<E: gpui_kit::InteractiveElement + gpui_kit::Styled> WhenHoverFill for E {}

/// A background only on the selected item.
trait WhenSelected: gpui_kit::Styled + Sized {
    fn when_selected(self, selected: bool, color: gpui_kit::Hsla) -> Self {
        if selected { self.bg(color) } else { self }
    }
}

impl<E: gpui_kit::Styled> WhenSelected for E {}

/// Whether `name` at the body size and `weight` is wider than `room` px.
fn overflows(name: &str, weight: gpui_kit::FontWeight, room: f32, window: &Window) -> bool {
    let (size, _, _, face) = Text::Body.metrics();
    let mut font = gpui_kit::font(face.family());
    font.weight = weight;
    let run = gpui_kit::TextRun {
        len: name.len(),
        font,
        color: gpui_kit::Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().layout_line(name, size, &[run], None).width) > room
}

impl RenderOnce for RailItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let forced = crate::theme::forced_colors(cx);
        let (size, line, weight, face) = Text::Body.metrics();
        // The selected name is a step heavier; measure it in the weight it is drawn in.
        let weight = if self.selected { gpui_kit::FontWeight::MEDIUM } else { weight };
        let room = self.width - RAIL_PAD_LEFT - RAIL_PAD_RIGHT - RAIL_SLOT - RAIL_GAP;
        let truncated = overflows(&self.name, weight, room, window);
        let mark = match (&self.problems, &self.changes) {
            (Some(label), _) => Some(count_pill("problems", Intent::Danger, label.clone(), forced, cx)),
            (None, Some(label)) => Some(count_pill("changes", Intent::Caution, label.clone(), forced, cx)),
            _ => None,
        };
        let fg = p.fg.hsla();
        let (ink, lift) = if self.dimmed {
            (p.subtle, p.muted)
        } else if self.selected {
            (p.fg, p.fg)
        } else {
            (p.muted, p.fg)
        };
        let lift = lift.hsla();
        let whisper = p.hover.with_alpha(RAIL_HOVER_ALPHA).hsla();
        // The selection is a neutral lift with an accent edge, never an accent block: beside a selected property row's
        // accent wash the two read as two things, not one shape.
        let bar = div()
            .absolute()
            .left_0()
            .top(px(RAIL_BAR_INSET))
            .bottom(px(RAIL_BAR_INSET))
            .w(px(2.))
            .when_selected(self.selected, p.accent.hsla());
        let mut row = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .aria_selected(self.selected)
            .test_support()
            .relative()
            .flex_none()
            .w_full()
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(RAIL_GAP))
            // The paddings count the 1 px edge, which is always there (clear until selected), so nothing shifts.
            .pl(px(RAIL_PAD_LEFT - 1.))
            .pr(px(RAIL_PAD_RIGHT - 1.))
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(if self.selected { crate::elevation::pane_rim(cx) } else { gpui_kit::transparent_black() })
            .cursor_pointer()
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .font_weight(weight)
            .text_color(ink.hsla())
            .child(bar)
            .child(div().flex_1().min_w_0().truncate().child(self.name.clone()))
            .child(div().flex_none().w(px(RAIL_SLOT)).h_full().flex().items_center().justify_end().children(mark));
        row = match (self.selected, forced) {
            (true, false) => row.bg(p.hover.hsla()),
            (true, true) => row,
            (false, false) => row.hover(move |s| s.bg(whisper).text_color(lift)),
            (false, true) => row.hover(move |s| s.text_color(fg)),
        };
        if truncated {
            row = row.tooltip(super::tip(self.name));
        }
        if let Some(handler) = self.on_click {
            row = row.on_click(move |_, window, cx| handler(window, cx));
        }
        row
    }
}

/// The header of a section that folds: one 38 px row with the title, its caret right after it, a dim count
/// ("4 fields") and a status at the right ("all default"), all on one centre line. It draws no box of its own: the
/// section's rows sit straight under it, and the app separates sections with a hairline. It keeps to the property
/// rows' measure, so its hover never runs across a wide pane.
///
/// # Use when
/// A category the form folds away until something in it is set.
/// # Don't use when
/// A category that is always open: use [`SectionHeading`].
/// # Example
/// ```ignore
/// CollapsibleHeader::new(("fold", s), "MP specific").count("4 fields").status("All default").open(open).on_toggle(toggle)
/// ```
#[derive(IntoElement)]
pub struct CollapsibleHeader {
    id: ElementId,
    title: SharedString,
    count: Option<SharedString>,
    status: Option<SharedString>,
    open: bool,
    on_toggle: Option<Handler>,
}

impl CollapsibleHeader {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        CollapsibleHeader { id: id.into(), title: title.into(), count: None, status: None, open: false, on_toggle: None }
    }
    /// Dim text right after the title ("4 fields").
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }
    /// Dim text at the right end ("all default", "2 changed").
    pub fn status(mut self, status: impl Into<SharedString>) -> Self {
        self.status = Some(status.into());
        self
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn on_toggle(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CollapsibleHeader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let focus = crate::focus::handle(&self.id, self.on_toggle.is_some(), window, cx);
        let hover = p.hover.with_alpha(RAIL_HOVER_ALPHA).hsla();
        let chevron = if self.open { Icon::ChevronDown.xsmall() } else { Icon::ChevronRight.xsmall() };
        let mut row = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_expanded(self.open)
            .test_support()
            .track_focus(&focus)
            .w_full()
            .max_w(px(super::PropertyRow::MEASURE))
            .h(px(38.))
            .flex()
            .items_center()
            .gap(Space::S2_5.px())
            .px(Space::S3.px())
            .rounded(Radius::Sm.px())
            .focus_ring(cx)
            .cursor_pointer()
            .when_hover_fill(!crate::theme::forced_colors(cx), hover)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(Space::S1_5.px())
                    .child(div().min_w_0().child(text(Text::BodyStrong, self.title).truncate()))
                    .child(chevron_box(chevron, p.muted))
                    .children(self.count.map(|c| div().flex_none().ml(Space::S1.px()).child(text(Text::MonoSmall, c).fg(Fg::Subtle)))),
            )
            .children(self.status.map(|s| div().flex_none().child(text(Text::MonoSmall, s).fg(Fg::Subtle))));
        if let Some(handler) = self.on_toggle {
            let key = handler.clone();
            row = row.on_click(move |_, window, cx| handler(window, cx)).on_key_down(move |event, window, cx| {
                if crate::focus::is_press(event, &["enter", "space"]) {
                    key(window, cx);
                }
            });
        }
        row.control(false)
    }
}

/// The form's chrome in every state a row and the rail take: `props/form` at the gallery's width, and
/// `props/form-wide` as the right end of a 1,600 px pane, where nothing may paint past the measure.
pub fn stories() -> crate::story::Stories {
    vec![
        crate::story::Story { name: "props/form", render: |_, cx| form_stories(false, cx) },
        crate::story::Story { name: "props/form-wide", render: |_, cx| form_stories(true, cx) },
        crate::story::Story { name: "props/cards", render: cards_stories },
        crate::story::Story { name: "props/cards-fields", render: card_fields_stories },
        crate::story::Story { name: "props/boxed-sections", render: boxed_sections_stories },
        crate::story::Story { name: "props/boxed-sections-lods", render: boxed_lods_stories },
        crate::story::Story { name: "props/boxed-sections-wide", render: boxed_wide_stories },
    ]
}

/// The inspector's cards: a section card whose flags sit three across in every state a cell takes, a row of three
/// inset cards, and a folded card (its header alone).
/// Story choices: a short value, a middling one and one too long for a narrow card.
const PRESETS: &[&str] = &["rigid", "performance", "default_destructible_debris_long"];

/// A quiet `ScrubNumber` kept between frames under `key`.
fn story_number(key: &'static str, label: &'static str, value: &'static str, window: &mut Window, cx: &mut App) -> gpui_kit::Entity<super::ScrubNumber> {
    window.use_keyed_state(key, cx, move |window, cx| super::ScrubNumber::new(label, value, window, cx))
}

/// A card's value editors: tight quiet choices (a short value, a middling one, a long one), field groups (a base
/// value and its multipliers, a four-part vector) at a row's width, and the choices in three narrow inset cards.
fn card_fields_stories(window: &mut Window, cx: &mut App) -> AnyElement {
    use super::{CardRow, ChoiceField, ChoiceOption, FieldGroup, PropertyRow, SectionCard};
    use crate::tokens::Width;
    let p = Theme::get(cx).palette;
    // A quiet choice kept between frames under `key`, showing `PRESETS[at]`.
    let story_choice = |key: &'static str, at: usize, window: &mut Window, cx: &mut App| {
        window.use_keyed_state(key, cx, move |window, cx| {
            ChoiceField::new("Physics preset", PRESETS.iter().map(|o| ChoiceOption::new(*o)).collect(), Some(at), window, cx)
        })
    };
    let weights = FieldGroup::new("f-weights", "Vertex weights")
        .part("Position", story_number("f-w-pos", "Position", "12", window, cx))
        .part("Normal", story_number("f-w-normal", "Normal", "1.54", window, cx))
        .part("UV", story_number("f-w-uv", "UV", "3.5", window, cx))
        .part("Vertex colour", story_number("f-w-colour", "Vertex colour", "0.008", window, cx));
    let cull = FieldGroup::new("f-cull", "Cull out diameter")
        .part("Base value", story_number("f-cull-base", "Base value", "0", window, cx))
        .part("Detail", story_number("f-cull-detail", "Detail", "1", window, cx))
        .part("Performance", story_number("f-cull-perf", "Performance", "1", window, cx));
    let preset = story_choice("f-preset", 0, window, cx);
    let middling = story_choice("f-preset-mid", 1, window, cx);
    let long = story_choice("f-preset-long", 2, window, cx);
    let physics = SectionCard::new("f-physics", "Physics")
        .child(PropertyRow::new("f-preset-row", "Physics preset", Width::FieldShort).editor(&preset))
        .child(PropertyRow::new("f-preset-mid-row", "Impact preset", Width::FieldShort).editor(&middling))
        .child(PropertyRow::new("f-preset-long-row", "Debris preset", Width::FieldShort).editor(&long))
        .child(PropertyRow::new("f-cull-row", "Cull out diameter", Width::FieldShort).wide().editor_element(cull))
        .child(PropertyRow::new("f-weights-row", "Vertex weights", Width::FieldShort).wide().editor_element(weights));
    let biases = [story_choice("f-bias-0", 0, window, cx), story_choice("f-bias-1", 1, window, cx), story_choice("f-bias-2", 2, window, cx)];
    let row = CardRow::new("f-lods").children(biases.iter().enumerate().map(|(i, bias)| {
        SectionCard::new(("f-lod", i), ["LOD 0", "LOD 1", "LOD 2"][i])
            .inset()
            .detail(["100% tris", "50% tris", "25% tris"][i])
            .pad(Space::S2)
            .gap(Space::S1)
            .child(PropertyRow::new(("f-lod-bias", i), "LOD bias", Width::FieldShort).bare().editor(bias))
    }));
    div()
        .size_full()
        .bg(p.card.hsla())
        .text_color(p.fg.hsla())
        .p(Space::S4.px())
        .flex()
        .flex_col()
        .gap(Space::S3.px())
        .child(physics)
        .child(row)
        .into_any_element()
}

/// One row of a boxed story: where it sits in its box, whether it is the first body row, and the row.
type SliceRow = (super::SectionEdge, bool, AnyElement);

/// General as a virtual list draws it: the heading, a choice, a field group and three rows of flags in every state.
fn boxed_general_stories(window: &mut Window, cx: &mut App) -> Vec<SliceRow> {
    use super::{ChoiceField, ChoiceOption, FieldGroup, FlagCell, FlagGrid, PropertyRow, SectionEdge};
    use crate::tokens::Width;
    let preset = window.use_keyed_state("b-preset", cx, |window, cx| {
        ChoiceField::new("Physics preset", PRESETS.iter().map(|o| ChoiceOption::new(*o)).collect(), Some(1), window, cx)
    });
    let cull = FieldGroup::new("b-cull", "Cull out diameter")
        .part("Base value", story_number("b-cull-base", "Base value", "0", window, cx))
        .part("Detail", story_number("b-cull-detail", "Detail", "1", window, cx))
        .part("Performance", story_number("b-cull-perf", "Performance", "1", window, cx));
    let flag = |id: &'static str, label: &'static str, on: bool| FlagCell::new(id, label, on).on_toggle(|_, _, _| {});
    let flags = [
        [flag("b-f0", "Do not use", false), flag("b-f1", "Not in editor", true), flag("b-f2", "Hero asset", true).selected(true).on_select(|_, _| {})],
        [flag("b-f3", "Cast shadows", true).changed("Off").on_undo(|_, _| {}), flag("b-f4", "Streamed", false), flag("b-f5", "Receive decals", true).inherited(true)],
        [flag("b-f6", "Two sided", false).disabled("Only for foliage."), flag("b-f7", "Static", true), flag("b-f8", "No physics", false)],
    ];
    let mut rows: Vec<SliceRow> = vec![
        (SectionEdge::Head, false, SectionHeading::new("General").boxed().detail("1 changed").fold("b-general", true, |_, _| {}).into_any_element()),
        (SectionEdge::Body, true, PropertyRow::new("b-preset-row", "Physics preset", Width::FieldShort).editor(&preset).into_any_element()),
        (SectionEdge::Body, false, PropertyRow::new("b-cull-row", "Cull out diameter", Width::FieldShort).wide().editor_element(cull).into_any_element()),
    ];
    let last = flags.len() - 1;
    for (i, row) in flags.into_iter().enumerate() {
        let grid = FlagGrid::new(("b-flags", i)).columns(3).children(row);
        let edge = if i == last { SectionEdge::Tail } else { SectionEdge::Body };
        rows.push((edge, false, div().px(Space::S1.px()).py(Space::S0_5.px()).child(grid).into_any_element()));
    }
    rows
}

/// A folded section: its boxed heading alone.
fn boxed_folded_stories() -> SliceRow {
    let heading = SectionHeading::new("Collision").boxed().detail("All default").fold("b-collision", false, |_, _| {});
    (super::SectionEdge::Solo, false, heading.into_any_element())
}

/// LODs as a virtual list draws it (the heading, the falloff plot, a row of three LOD cards), then a section that
/// folds from its compact header, open, with one row (its head, then its tail).
fn boxed_lods_rows_stories() -> Vec<SliceRow> {
    use super::{CardRow, FlagCell, PropertyRow, SectionCard, SectionEdge};
    use crate::plot::{Plot, PlotDot, PlotLine, PlotTone};
    use crate::tokens::Width;
    let value = |v: &'static str| text(Text::Mono, v);
    let plot = Plot::new(68., |w, h| {
        let shares = [100., 50., 25.];
        let band = w / 3.;
        let y = |s: f32| 8. + (1. - s / 100.) * (h - 16.);
        let points = shares.iter().enumerate().flat_map(|(i, s)| [[band * i as f32, y(*s)], [band * (i + 1) as f32, y(*s)]]).collect();
        let dots = shares.iter().enumerate().map(|(i, s)| PlotDot { centre: [band * (i as f32 + 0.5), y(*s)], radius: 3., picked: false }).collect();
        vec![PlotLine { tone: PlotTone::Accent, points, dots }]
    })
    .grid_lines(3)
    .fill_under(true);
    let curve = SectionCard::new("b-curve", "LOD falloff").inset().detail("100% → 50% → 25%").child(plot);
    let cards = CardRow::new("b-lod-row").children((0..3usize).map(|i| {
        SectionCard::new(("b-lod", i), ["LOD 0", "LOD 1", "LOD 2"][i])
            .inset()
            .detail(["Source · 100%", "50% tris", "25% tris"][i])
            .pad(Space::S2)
            .gap(Space::S1)
            .child(PropertyRow::new(("b-dist", i), "Distance", Width::FieldShort).bare().editor_element(value(["0", "600", "1400"][i])))
            .child(FlagCell::new(("b-lod-shadow", i), "Shadow LOD", i == 2).on_toggle(|_, _, _| {}))
    }));
    let folding = CollapsibleHeader::new("b-mp", "MP specific").count("1 field").status("1 changed").open(true).on_toggle(|_, _| {});
    vec![
        (SectionEdge::Head, false, SectionHeading::new("LODs").boxed().detail("3 levels").fold("b-lods", true, |_, _| {}).into_any_element()),
        (SectionEdge::Body, true, div().px(Space::S1.px()).py(Space::S1_5.px()).child(curve).into_any_element()),
        (SectionEdge::Tail, false, div().px(Space::S1.px()).py(Space::S1_5.px()).child(cards).into_any_element()),
        (SectionEdge::Head, false, div().px(Space::S1.px()).py(Space::S0_5.px()).child(folding).into_any_element()),
        (SectionEdge::Tail, true, PropertyRow::new("b-mp-damage", "MP damage", Width::FieldShort).changed("40").editor_element(value("45")).into_any_element()),
    ]
}

/// The rows stacked with no gap, as a `FlowList` stacks them, each in its `SectionSlice`, on the editor's surface.
/// `wide` is the right end of a 1,600 px pane (x 700 to 1,600, as `props/form-wide`): every box stops at the measure.
fn boxed_stack_stories(rows: Vec<SliceRow>, wide: bool, cx: &App) -> AnyElement {
    let p = Theme::get(cx).palette;
    let stack = rows.into_iter().enumerate().map(|(i, (edge, body_top, row))| super::SectionSlice::new(edge, row).first(i == 0).body_top(body_top));
    let body = div().flex().flex_col().size_full().bg(p.card.hsla()).text_color(p.fg.hsla()).children(stack);
    if wide {
        div().size_full().overflow_hidden().child(div().relative().left(px(-700.)).w(px(1600.)).h_full().child(body)).into_any_element()
    } else {
        body.into_any_element()
    }
}

/// A virtual list's form drawn as boxed sections: General (a choice, a field group, three rows of flags in every
/// state) and a folded section (its heading alone).
fn boxed_sections_stories(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut rows = boxed_general_stories(window, cx);
    rows.push(boxed_folded_stories());
    boxed_stack_stories(rows, false, cx)
}

/// LODs (the falloff plot and a row of LOD cards) and a section that folds from its compact header.
fn boxed_lods_stories(_: &mut Window, cx: &mut App) -> AnyElement {
    boxed_stack_stories(boxed_lods_rows_stories(), false, cx)
}

/// General's right end in a pane wider than the measure: the box, its flags and its field group all end at 960 px.
fn boxed_wide_stories(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut rows = boxed_general_stories(window, cx);
    rows.push(boxed_folded_stories());
    boxed_stack_stories(rows, true, cx)
}

fn cards_stories(_: &mut Window, cx: &mut App) -> AnyElement {
    use super::{CardRow, FlagCell, FlagGrid, PropertyRow, SectionCard};
    use crate::tokens::Width;
    let p = Theme::get(cx).palette;
    let value = |v: &'static str| text(Text::Mono, v);
    let flags = FlagGrid::new("c-flags")
        .columns(3)
        .child(FlagCell::new("c-plain", "Do not use", false).tip("doNotUse", "Hides the asset from every picker.", "0").on_toggle(|_, _, _| {}))
        .child(FlagCell::new("c-on", "Not in editor", true).on_toggle(|_, _, _| {}))
        .child(FlagCell::new("c-selected", "Hero asset", true).selected(true).on_select(|_, _| {}).on_toggle(|_, _, _| {}))
        .child(FlagCell::new("c-changed", "Cast shadows", true).changed("Off").on_undo(|_, _| {}).on_toggle(|_, _, _| {}))
        .child(FlagCell::new("c-problem", "Streamed", true).problem(Some("Needs a streaming volume.")).on_toggle(|_, _, _| {}))
        .child(FlagCell::new("c-inherited", "Receive decals", true).inherited(true).on_toggle(|_, _, _| {}))
        .child(FlagCell::new("c-disabled", "Two sided", false).disabled("Only for foliage."))
        .child(FlagCell::new("c-read-only", "A flag whose name is too long for its column", true).read_only("A stock asset can't be edited."));
    let general = SectionCard::new("c-general", "General")
        .tip("What the asset is and where it shows.")
        .detail("2 changed")
        .actions(crate::controls::Badge::new("xmodel"))
        .child(flags);
    let lods = CardRow::new("c-lods").children((0..3usize).map(|i| {
        let tris = ["100% tris", "50% tris", "25% tris"][i];
        SectionCard::new(("c-lod", i), format!("LOD {i}"))
            .inset()
            .detail(tris)
            .child(PropertyRow::new(("c-dist", i), "Distance", Width::FieldShort).bare().editor_element(value(["0", "600", "1400"][i])))
            .child(FlagGrid::new(("c-lod-flags", i)).columns(1).child(FlagCell::new(("c-lod-shadow", i), "Shadow LOD", i == 2).on_toggle(|_, _, _| {})))
    }));
    let levels = SectionCard::new("c-levels", "Levels of detail").detail("3 levels").fold("c-levels-fold", true, |_, _| {}).pad(Space::S3).gap(Space::S3).child(lods);
    let folded = SectionCard::new("c-collision", "Collision").detail("All default").fold("c-collision-fold", false, |_, _| {}).child(value("hidden"));
    div()
        .size_full()
        .bg(p.card.hsla())
        .text_color(p.fg.hsla())
        .p(Space::S4.px())
        .flex()
        .flex_col()
        .gap(Space::S3.px())
        .child(general)
        .child(levels)
        .child(folded)
        .into_any_element()
}

fn form_stories(wide: bool, cx: &mut App) -> AnyElement {
    use super::PropertyRow;
    use crate::tokens::Width;
    let p = Theme::get(cx).palette;
    let value = |v: &'static str| text(Text::Mono, v);
    let row = |id: &'static str, label: &'static str| PropertyRow::new(id, label, Width::FieldShort);
    // Each theme's shot is its own pulse, so every theme shows the flash near its peak.
    let pulse = Theme::get(cx).id as u64;
    let form = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(SectionHeading::new("Damage").first(true).detail("3 changed"))
        .child(row("f-plain", "Damage").editor_element(value("150")))
        .child(row("f-inherited", "Min damage").inherited(true).editor_element(value("80")))
        .child(row("f-changed", "Range").changed("1200").editor_element(value("1500")))
        .child(row("f-selected", "Fire time").selected(true).editor_element(value("0.1")))
        .child(row("f-both", "Reload time").selected(true).changed("2.4").editor_element(value("2.1")))
        .child(row("f-problem", "Clip size").problem(Some("Must be at least 1.")).changed("30").editor_element(value("0")))
        .child(row("f-disabled", "Burst count").disabled("Only for burst weapons.").editor_element(value("3")))
        .child(FormSubheading::new("Optic 1"))
        .child(row("f-flash", "Spread").flash(pulse).editor_element(value("2.5")))
        .child(row("f-wide", "Kick").wide().changed("0 0").editor_element(value("1.5 0.75")))
        .child(SectionHeading::new("Ammo options").detail("1 changed").fold("f-fold", true, |_, _| {}))
        .child(row("f-ammo", "Ammo name").inherited(true).editor_element(value("ammo_ar")))
        .child(div().h(px(12.)))
        .child(CollapsibleHeader::new("f-collapse", "MP specific").count("4 fields").status("All default").on_toggle(|_, _| {}));
    let names = [("Damage", 3, 1), ("Ammo options", 1, 0), ("Crosshair options", 0, 0), ("Movement, sprint and lean", 12, 0), ("Aim assist (console)", 0, 0)];
    let mut rail = div().flex_none().w(px(Width::SectionRail.px())).p(Space::S2.px()).flex().flex_col().gap(Space::S0_5.px());
    for (i, (name, changes, problems)) in names.into_iter().enumerate() {
        rail = rail.child(
            RailItem::new(("f-rail", i), name)
                .selected(i == 0)
                .dimmed(i == 4)
                .changes((changes > 0).then(|| SharedString::from(format!("{changes} changes"))))
                .problems((problems > 0).then(|| SharedString::from(format!("{problems} problem")))),
        );
    }
    let body = div().flex().size_full().bg(p.card.hsla()).text_color(p.fg.hsla()).child(rail).child(form);
    if wide {
        // The right end of a 1,600 px pane: the window shows x 700 to 1,600, the measure ends at 260 in the shot.
        div().size_full().overflow_hidden().child(div().relative().left(px(-700.)).w(px(1600.)).h_full().child(body)).into_any_element()
    } else {
        body.into_any_element()
    }
}
