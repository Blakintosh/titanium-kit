//! The form's structure: category headings, group labels, the section rail and the folding section header.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use crate::controls::Dot;
use crate::focus::FocusRing as _;
use crate::icon::Icon;
use crate::primitives::text;
use crate::theme::{Fg, Intent, Theme};
use crate::tokens::{Radius, Space, Text};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A category heading in the property form: 14.5 px semibold, a hairline above it (except the first) and room
/// before it, so a new category reads as a break. `detail` is a small dim mono note at the right ("1 changed");
/// `actions` sit beside the title.
///
/// # Use when
/// The first line of a category of `PropertyRow`s.
/// # Don't use when
/// A group inside a category: use [`FormSubheading`]. A section that folds: use [`CollapsibleHeader`].
/// # Example
/// ```ignore
/// SectionHeading::new("Ammo Options").first(i == 0).detail("1 changed")
/// ```
#[derive(IntoElement)]
pub struct SectionHeading {
    title: SharedString,
    tip: Option<SharedString>,
    detail: Option<SharedString>,
    first: bool,
    actions: Vec<AnyElement>,
}

impl SectionHeading {
    pub fn new(title: impl Into<SharedString>) -> Self {
        SectionHeading { title: title.into(), tip: None, detail: None, first: false, actions: Vec::new() }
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
}

impl RenderOnce for SectionHeading {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let mut title = text(Text::SectionHeading, self.title.clone());
        if let Some(tip) = self.tip {
            title = title.tooltip(tip);
        }
        let row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .px(Space::S3.px())
            .pb(Space::S2.px())
            .pt(if self.first { Space::S1.px() } else { Space::S5.px() })
            .child(title)
            .children(self.actions)
            .child(div().flex_1())
            .children(self.detail.map(|d| text(Text::MonoSmall, d).fg(Fg::Subtle)));
        let row = if self.first { row } else { row.border_t_1().border_color(p.border.hsla()) };
        div()
            .id("section-heading")
            .role(Role::Heading)
            .aria_label(self.title)
            .test_support()
            .w_full()
            .pt(if self.first { Space::S0.px() } else { Space::S2.px() })
            .child(row)
    }
}

/// A small uppercase dim label for a group inside a category ("OPTIC 1"). Its text starts at the label column's
/// left edge, the same as the field labels under it. (GPUI has no letter spacing, so the caps carry the look.) The
/// room above it is wider than below, so it reads as the head of the rows under it, not the tail of the ones above.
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .px(Space::S3.px())
            .pt(Space::S5.px())
            .pb(Space::S1.px())
            .child(text(Text::Overline, self.label.to_uppercase()).fg(Fg::Subtle).truncate())
    }
}

/// How wide a [`RailItem`] is inside a `Width::SectionRail` column with `Space::S2` padding.
pub const RAIL_ITEM_WIDTH: f32 = 212. - 16.;

const RAIL_PAD_LEFT: f32 = 12.;
const RAIL_PAD_RIGHT: f32 = 10.;
/// The fixed right-hand slot of a rail item: a mark never sits over the name.
const RAIL_SLOT: f32 = 12.;
const RAIL_GAP: f32 = 6.;

/// One entry of the section rail: 30 px tall, 12 px in from the left, the name truncating before a fixed right slot
/// that holds the changed/problem dot. A name that doesn't fit shows in full in a tooltip.
///
/// # Use when
/// The list of categories beside a form (in a `Width::SectionRail` column with `Space::S2` padding).
/// # Don't use when
/// A list of things that open: use `ListRow`.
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
    /// The section has changes; the dot's tooltip ("2 changes"). `None` for none.
    pub fn changes(mut self, label: Option<SharedString>) -> Self {
        self.changes = label;
        self
    }
    /// The section has problems; the dot's tooltip ("1 problem"). Rose wins the one slot over amber.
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

/// Whether `name` at the body size is wider than `room` px.
fn overflows(name: &str, room: f32, window: &Window) -> bool {
    let (size, _, weight, face) = Text::Body.metrics();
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
        let room = self.width - RAIL_PAD_LEFT - RAIL_PAD_RIGHT - RAIL_SLOT - RAIL_GAP;
        let truncated = overflows(&self.name, room, window);
        let mark = match (&self.problems, &self.changes) {
            (Some(label), _) => Some(Dot::new("problems", Intent::Danger, label.clone())),
            (None, Some(label)) => Some(Dot::new("changes", Intent::Caution, label.clone())),
            _ => None,
        };
        let (size, line, _, face) = Text::Body.metrics();
        let hover = p.hover.hsla();
        let fg = p.fg.hsla();
        let mut row = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .aria_selected(self.selected)
            .test_support()
            .flex_none()
            .w_full()
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(RAIL_GAP))
            .pl(px(RAIL_PAD_LEFT))
            .pr(px(RAIL_PAD_RIGHT))
            .rounded(Radius::Sm.px())
            .cursor_pointer()
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .text_color(if self.dimmed {
                p.subtle.hsla()
            } else if self.selected {
                fg
            } else {
                p.muted.hsla()
            })
            .child(div().flex_1().min_w_0().truncate().child(self.name.clone()))
            .child(div().flex_none().w(px(RAIL_SLOT)).h_full().flex().items_center().justify_center().children(mark));
        row = if self.selected { row.bg(p.accent.with_alpha(0.16).hsla()) } else { row.hover(move |s| s.bg(hover).text_color(fg)) };
        if truncated {
            row = row.tooltip(super::tip(self.name));
        }
        if let Some(handler) = self.on_click {
            row = row.on_click(move |_, window, cx| handler(window, cx));
        }
        row
    }
}

/// The header of a section that folds: one 38 px row with the chevron, the title, a dim count after it ("4 fields")
/// and a status at the right ("all default"), all on one centre line. When open, its bottom corners square off to
/// meet the section's body.
///
/// # Use when
/// A category the form folds away until something in it is set.
/// # Don't use when
/// A category that is always open: use [`SectionHeading`].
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
        let radius = Radius::Md.px();
        let hover = p.hover.hsla();
        let chevron = if self.open { Icon::ChevronDown.xsmall() } else { Icon::ChevronRight.xsmall() };
        let mut row = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_expanded(self.open)
            .test_support()
            .track_focus(&focus)
            .w_full()
            .h(px(38.))
            .flex()
            .items_center()
            .gap(Space::S2_5.px())
            .px(Space::S3.px())
            .focus_ring(cx)
            .border_color(p.border.hsla())
            .bg(p.card.hsla())
            .rounded_t(radius)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(div().flex_none().text_color(p.muted.hsla()).child(chevron))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(Space::S2.px())
                    .child(div().min_w_0().child(text(Text::BodyStrong, self.title).truncate()))
                    .children(self.count.map(|c| div().flex_none().child(text(Text::MonoSmall, c).fg(Fg::Subtle)))),
            )
            .children(self.status.map(|s| div().flex_none().child(text(Text::MonoSmall, s).fg(Fg::Subtle))));
        if !self.open {
            row = row.rounded_b(radius);
        }
        if let Some(handler) = self.on_toggle {
            let key = handler.clone();
            row = row.on_click(move |_, window, cx| handler(window, cx)).on_key_down(move |event, window, cx| {
                if crate::focus::is_press(event, &["enter", "space"]) {
                    key(window, cx);
                }
            });
        }
        row
    }
}
