//! The inspector's cards: [`SectionCard`] (a framed section plate), [`CardRow`] (sibling cards side by side),
//! [`FieldGroup`] (one property's related values in one capsule), and [`FlagGrid`] with its [`FlagCell`]s (a
//! section's toggles in aligned columns).

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use crate::button::IconButton;
use crate::controls::Checkbox;
use crate::focus::{Control as _, FocusRing as _};
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::menu_view::ContextMenuExt as _;
use crate::primitives::text;
use crate::theme::{Fg, Theme};
use crate::tokens::{ControlSize, Radius, Space, Text};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A card's lifted fill over the pane it sits in, in a dark theme: a veil of the raised surface.
const CARD_LIFT: f32 = 0.28;
/// An inset card's fill in the light theme: a veil of the base surface, so it reads as a step down from its parent.
const INSET_VEIL: f32 = 0.45;

/// A framed section of an inspector: a plate with a hairline rim, a header bar (title, actions, a dim mono detail at
/// the right) and a body that stacks its children. `inset` is the smaller, deeper plate for cards that repeat inside
/// another ("LOD 0", "LOD 1", "LOD 2"). With [`Self::fold`] the header folds the body away.
///
/// # Use when
/// A group of an inspector's properties that reads as one object: a section of a control deck, one of several
/// repeating sub-records side by side (in a [`CardRow`]).
/// # Don't use when
/// A category in a plain property form: use `SectionHeading`, which draws no box. The content card of a window: use
/// `Card`.
/// # Example
/// ```ignore
/// SectionCard::new("general", "General")
///     .detail("2 changed")
///     .child(FlagGrid::new("flags").child(FlagCell::new("hero", "Hero asset", true).on_toggle(toggle)))
/// ```
#[derive(IntoElement)]
pub struct SectionCard {
    id: ElementId,
    title: SharedString,
    inset: bool,
    detail: Option<SharedString>,
    tip: Option<SharedString>,
    actions: Vec<AnyElement>,
    fold: Option<(ElementId, bool, Handler)>,
    gap: Space,
    pad: Space,
    grow: bool,
    children: Vec<AnyElement>,
}

impl SectionCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        SectionCard {
            id: id.into(),
            title: title.into(),
            inset: false,
            detail: None,
            tip: None,
            actions: Vec::new(),
            fold: None,
            gap: Space::S1_5,
            pad: Space::S3,
            grow: false,
            children: Vec::new(),
        }
    }
    /// The deeper plate for a card inside a card: the base surface, a smaller title and a tighter header.
    pub fn inset(mut self) -> Self {
        self.inset = true;
        self
    }
    /// Small dim mono text at the header's right end ("3 changed", "50% tris"). Empty leaves it out.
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
    /// A tag or button in the header, after the title and before the detail.
    pub fn actions(mut self, element: impl IntoElement) -> Self {
        self.actions.push(element.into_any_element());
        self
    }
    /// Folds from its title: a chevron after it (down open, right folded), and a click, Enter or Space on the title
    /// calls `on_toggle`. While `open` is false the card is its header alone: the body isn't drawn.
    pub fn fold(mut self, id: impl Into<ElementId>, open: bool, on_toggle: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.fold = Some((id.into(), open, Rc::new(on_toggle)));
        self
    }
    /// The room between the body's children (6 px unless set).
    pub fn gap(mut self, gap: Space) -> Self {
        self.gap = gap;
        self
    }
    /// The body's padding (12 px unless set).
    pub fn pad(mut self, pad: Space) -> Self {
        self.pad = pad;
        self
    }
    /// Takes an equal share of a row's width, for cards placed side by side without a [`CardRow`].
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for SectionCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let forced = crate::theme::forced_colors(cx);
        let rim = crate::elevation::pane_rim(cx);
        // A contrast theme has no veils: the card is the card surface inside the system's edge.
        let fill = match (forced, dark, self.inset) {
            (true, _, _) => p.card,
            (false, true, true) => p.base,
            (false, true, false) => p.raised.with_alpha(CARD_LIFT),
            (false, false, true) => p.base.with_alpha(INSET_VEIL),
            (false, false, false) => p.card,
        };
        let open = self.fold.as_ref().is_none_or(|(_, open, _)| *open);

        let mut title = text(if self.inset { Text::BodyStrong } else { Text::SectionHeading }, self.title.clone()).truncate();
        if let Some(tip) = self.tip {
            title = title.tooltip(tip);
        }
        let title = match self.fold {
            None => div().min_w_0().child(title).into_any_element(),
            Some((id, open, handler)) => {
                let focus = crate::focus::handle(&id, true, window, cx);
                let chevron = if open { Icon::ChevronDown.xsmall() } else { Icon::ChevronRight.xsmall() };
                let key = handler.clone();
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(self.title.clone())
                    .aria_expanded(open)
                    .min_h(Space::S6.px())
                    .test_support()
                    .track_focus(&focus)
                    .focus_ring(cx)
                    .rounded(Radius::Sm.px())
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(Space::S1_5.px())
                    .cursor_pointer()
                    .child(div().min_w_0().child(title))
                    .child(super::section::chevron_box(chevron, p.muted))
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

        let (head_x, head_y) = if self.inset { (Space::S3, Space::S1_5) } else { (Space::S4, Space::S2) };
        let mut header = div()
            .w_full()
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .min_h(Space::S6.px() + head_y.px() * 2.)
            .px(head_x.px())
            .py(head_y.px())
            .child(title)
            .children(self.actions)
            .child(div().flex_1())
            .children(self.detail.map(|d| div().flex_none().child(text(Text::MonoSmall, d).fg(Fg::Subtle))));
        if open {
            header = header.border_b_1().border_color(rim);
        }

        let body = open.then(|| div().w_full().flex().flex_col().gap(self.gap.px()).p(self.pad.px()).children(self.children));

        let card = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title)
            .test_support()
            .flex()
            .flex_col()
            .rounded(Radius::Md.px())
            .border_1()
            .border_color(rim)
            .bg(fill.hsla())
            .shadow(crate::elevation::pane_sheen(cx))
            .child(header)
            .children(body);
        if self.grow { card.flex_1().min_w_0() } else { card.w_full() }
    }
}

/// Where one row of a boxed section sits in its box, for [`SectionSlice`]: the whole box (a folded heading, a lone
/// line), its head (the heading, with the divider under it), a row of its body, or its last row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionEdge {
    Solo,
    Head,
    Body,
    Tail,
}

/// The room above a box (8 px as the form's first, 6 after another box) and under its last row's outside (6 px), so
/// two boxes sit 12 px apart and the first one's top meets the rail's first item.
const SLICE_TOP_FIRST: Space = Space::S2;
const SLICE_TOP: Space = Space::S1_5;
const SLICE_BOTTOM: Space = Space::S1_5;
/// The room under a box's last row, inside its rim, and over its first body row, under the heading's divider.
const SLICE_BODY_END: Space = Space::S2;
const SLICE_BODY_TOP: Space = Space::S1_5;

/// One row of a boxed section in a virtual list: the list draws a section as its heading row then its body rows, one
/// list row each, and each row wrapped in a slice draws its part of one framed plate (the plate's fill, its side rims,
/// the heading's rounded top and divider, the last row's rounded foot), so the rows read as one [`SectionCard`] with
/// no seams while only the rows in view are built. Every slice spans the pane width cleanly so there is no dead gutter
/// on wide screens, while individual rows and flag grids keep comfortable reading measures inside. A body row is inset
/// 4 px inside the rim; a heading row is not (give it `SectionHeading::boxed`, whose title starts on the labels' edge).
///
/// # Use when
/// The sections of a long virtualised form (`FlowList`) should read as boxes, as [`SectionCard`]s do in a short one.
/// [`Self::chrome_height`] is what a slice adds to its row's height, for a list's height hints.
/// # Don't use when
/// The section's rows are all built at once: use [`SectionCard`]. A form of plain categories: use `SectionHeading`
/// alone.
/// # Example
/// ```ignore
/// let (edge, first, body_top) = slice_edge(&deck, i);
/// SectionSlice::new(edge, row).first(first).body_top(body_top)
/// ```
#[derive(IntoElement)]
pub struct SectionSlice {
    edge: SectionEdge,
    first: bool,
    body_top: bool,
    child: AnyElement,
}

impl SectionSlice {
    pub fn new(edge: SectionEdge, child: impl IntoElement) -> Self {
        SectionSlice { edge, first: false, body_top: false, child: child.into_any_element() }
    }
    /// The form's first box: a little more room above it (8 px, not 6), where no box ends before it.
    pub fn first(mut self, first: bool) -> Self {
        self.first = first;
        self
    }
    /// The first body row under the heading: 6 px of room under the divider.
    pub fn body_top(mut self, body_top: bool) -> Self {
        self.body_top = body_top;
        self
    }

    /// What a slice adds to its row's height: the room outside the box, its rims, and the room inside above the first
    /// body row and under the last.
    pub fn chrome_height(edge: SectionEdge, first: bool, body_top: bool) -> f32 {
        let top = if first { SLICE_TOP_FIRST } else { SLICE_TOP };
        let px = |s: Space| f32::from(s.px());
        let inner_top = if body_top && matches!(edge, SectionEdge::Body | SectionEdge::Tail) { px(SLICE_BODY_TOP) } else { 0. };
        inner_top
            + match edge {
                SectionEdge::Solo => px(top) + 2. + px(SLICE_BOTTOM),
                SectionEdge::Head => px(top) + 2.,
                SectionEdge::Body => 0.,
                SectionEdge::Tail => 1. + px(SLICE_BODY_END) + px(SLICE_BOTTOM),
            }
    }
}

impl RenderOnce for SectionSlice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let forced = crate::theme::forced_colors(cx);
        // A contrast theme has no veils and no sheen: the system's strong edge alone draws the box.
        let rim = if forced { p.border_strong.hsla() } else { crate::elevation::pane_rim(cx) };
        let radius = Radius::Md.px();
        let edge = self.edge;
        let top = if self.first { SLICE_TOP_FIRST } else { SLICE_TOP };

        let mut plate = div().w_full().flex().flex_col().border_color(rim);
        plate = match edge {
            SectionEdge::Solo => plate.border_1().rounded(radius),
            // The heading's own foot rim is the divider between it and the body.
            SectionEdge::Head => plate.border_1().rounded_t(radius),
            SectionEdge::Body => plate.border_l_1().border_r_1().px(Space::S1.px()),
            SectionEdge::Tail => plate.border_l_1().border_r_1().border_b_1().rounded_b(radius).px(Space::S1.px()).pb(SLICE_BODY_END.px()),
        };
        if self.body_top && matches!(edge, SectionEdge::Body | SectionEdge::Tail) {
            plate = plate.pt(SLICE_BODY_TOP.px());
        }
        if !forced {
            // The card's plate: a lifted veil of the raised surface in a dark theme, the raised white in the light one.
            plate = plate.bg(if dark { p.raised.with_alpha(CARD_LIFT) } else { p.raised }.hsla());
            // The top catchlight on the head alone; nothing casts down onto the row under it.
            if matches!(edge, SectionEdge::Solo | SectionEdge::Head) {
                plate = plate.shadow(crate::elevation::pane_sheen(cx).into_iter().filter(|s| s.inset).collect());
            }
        }

        let mut outer = div().w_full().px(Space::S3.px());
        if matches!(edge, SectionEdge::Solo | SectionEdge::Head) {
            outer = outer.pt(top.px());
        }
        if matches!(edge, SectionEdge::Solo | SectionEdge::Tail) {
            outer = outer.pb(SLICE_BOTTOM.px());
        }
        outer.child(plate.child(self.child))
    }
}

/// A row of sibling cards at equal widths and one height ("LOD 0 | LOD 1 | LOD 2").
///
/// # Use when
/// Two to four [`SectionCard`]s that describe the same kind of thing and are read across.
/// # Don't use when
/// Compact toggles in columns: use [`FlagGrid`]. Panes the user resizes: use `Splitter`.
/// # Example
/// ```ignore
/// CardRow::new("lods").children((0..3).map(|i| SectionCard::new(("lod", i), format!("LOD {i}")).inset()))
/// ```
#[derive(IntoElement)]
pub struct CardRow {
    id: ElementId,
    gap: Space,
    children: Vec<AnyElement>,
}

impl CardRow {
    pub fn new(id: impl Into<ElementId>) -> Self {
        CardRow { id: id.into(), gap: Space::S3, children: Vec::new() }
    }
    /// The room between the cards (12 px unless set).
    pub fn gap(mut self, gap: Space) -> Self {
        self.gap = gap;
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for CardRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .w_full()
            .flex()
            .items_stretch()
            .gap(self.gap.px())
            .children(self.children.into_iter().map(|card| div().flex_1().min_w_0().flex().child(card)))
    }
}

/// One property's related values joined in one capsule: each part is a quiet caption beside its editor, the parts
/// share the capsule's width and a hairline parts them ("Position 12 | Normal 1.54 | UV 3.5 | Vertex colour 0.008").
/// The capsule is a faint recess inside a hairline rim, 30 px tall, so it sits in a 32 px `PropertyRow`. Each part
/// starts at its caption's width and the parts share the rest; when the row is narrow, a caption truncates before its
/// editor gives up its last 60 px.
///
/// # Use when
/// A vector or tuple whose parts are read together (a vector's X Y Z, a base value and its multipliers), in a
/// `PropertyRow`'s value slot (usually `.wide()`).
/// # Don't use when
/// Values that are separate properties: give each its own `PropertyRow`. Toggles: use a [`FlagGrid`]. A choice of
/// one of several options: use `Segmented`.
/// # Example
/// ```ignore
/// PropertyRow::new("weights", "Vertex weights", column).wide().editor_element(
///     FieldGroup::new("weights-group", "Vertex weights").part("Position", position.clone()).part("Normal", normal.clone()),
/// )
/// ```
#[derive(IntoElement)]
pub struct FieldGroup {
    id: ElementId,
    label: SharedString,
    parts: Vec<(SharedString, AnyElement)>,
}

impl FieldGroup {
    /// `label` names the group for accessibility (the row's label, usually).
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        FieldGroup { id: id.into(), label: label.into(), parts: Vec::new() }
    }
    /// One part: its caption ("X", "Detail"), then its editor. An empty caption leaves the caption out.
    pub fn part(mut self, caption: impl Into<SharedString>, editor: impl IntoElement) -> Self {
        self.parts.push((caption.into(), editor.into_any_element()));
        self
    }
}

/// A group's recess over its row, in a dark theme (a veil of `sunken`) and in the light one (a veil of `base`).
const GROUP_RECESS_DARK: f32 = 0.55;
const GROUP_RECESS_LIGHT: f32 = 0.45;
/// The least an editor in a group keeps when the row is narrow (five digits of mono and the field's padding); its
/// caption truncates first.
const GROUP_EDITOR_MIN: f32 = 60.;

impl RenderOnce for FieldGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (p, dark) = (theme.palette, theme.id.is_dark());
        let forced = crate::theme::forced_colors(cx);
        let rim = crate::elevation::pane_rim(cx);
        let parts = self.parts.into_iter().enumerate().map(move |(i, (caption, editor))| {
            // A caption truncates first when the row is narrow; its tooltip still names the part.
            let caption = (!caption.is_empty())
                .then(|| div().flex_initial().min_w_0().child(text(Text::Caption, caption.clone()).fg(Fg::Subtle).truncate().tooltip(caption)));
            // A part starts at what it holds and shares what is left, so a long caption keeps its room beside a short one.
            let part = div()
                .flex_auto()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .gap(Space::S1_5.px())
                .pl(Space::S2.px())
                .pr(Space::S0_5.px())
                .children(caption)
                .child(div().flex_1().min_w(px(GROUP_EDITOR_MIN)).child(editor));
            if i == 0 { part } else { part.border_l_1().border_color(rim) }
        });
        let group = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.label)
            .test_support()
            .w_full()
            .min_w_0()
            .h(super::field_height() + px(2.))
            .flex()
            .items_center()
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(rim)
            .children(parts);
        // A contrast theme has no veils: the rim alone holds the parts.
        match (forced, dark) {
            (true, _) => group,
            (false, true) => group.bg(p.sunken.with_alpha(GROUP_RECESS_DARK).hsla()),
            (false, false) => group.bg(p.base.with_alpha(GROUP_RECESS_LIGHT).hsla()),
        }
    }
}

/// Lays its children out in equal columns, row after row, so a section's toggles line up down the inspector. A last
/// row that isn't full keeps its empty columns: nothing stretches to fill them.
///
/// # Use when
/// A section's boolean properties as [`FlagCell`]s, two or three across.
/// # Don't use when
/// Properties with values to read or type: use `PropertyRow`s, one per line. Whole cards side by side: use
/// [`CardRow`].
/// # Example
/// ```ignore
/// FlagGrid::new("flags").columns(3).children(flags.iter().map(|f| FlagCell::new(f.id, f.label, f.on)))
/// ```
#[derive(IntoElement)]
pub struct FlagGrid {
    id: ElementId,
    columns: usize,
    gap: Space,
    children: Vec<AnyElement>,
}

impl FlagGrid {
    pub fn new(id: impl Into<ElementId>) -> Self {
        FlagGrid { id: id.into(), columns: 3, gap: Space::S3, children: Vec::new() }
    }
    /// How many columns (3 unless set; at least 1).
    pub fn columns(mut self, columns: usize) -> Self {
        self.columns = columns.max(1);
        self
    }
    /// The room between columns (12 px unless set). Rows sit 2 px apart, as a rail's items do.
    pub fn gap(mut self, gap: Space) -> Self {
        self.gap = gap;
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for FlagGrid {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut cells = self.children.into_iter().peekable();
        let mut rows = Vec::new();
        while cells.peek().is_some() {
            let mut row = div().w_full().flex().items_center().gap(self.gap.px());
            // A slot with no cell left is an empty column, so the last row's cells keep the widths of those above.
            for _ in 0..self.columns {
                row = row.child(div().flex_1().min_w_0().flex().children(cells.next()));
            }
            rows.push(row);
        }
        div().id(self.id).w_full().max_w(px(super::PropertyRow::MEASURE)).flex().flex_col().gap(Space::S0_5.px()).children(rows)
    }
}

/// A cell's height: a rail item's, so a grid of flags and the rail beside it keep one rhythm.
const CELL_HEIGHT: f32 = 30.;
/// How far the state bar stops short of the cell's top and bottom.
const CELL_BAR_INSET: f32 = 6.;
/// The washes and the hover whisper, as `PropertyRow`'s: a cell among rows reads as one of them.
const HOVER_ALPHA: f32 = 0.5;
const SELECTED_WASH: f32 = 0.10;
const CHANGED_WASH: f32 = 0.05;
const PROBLEM_WASH: f32 = 0.06;
/// A cell's resting plate: a veil of the recess in a dark theme, of the base in the light one, so each toggle is a
/// cell of its own inside a hairline rim.
/// The label's tooltip line for a value that comes from the parent chain.
const INHERITED: &str = "Inherited — matches the parent chain value.";

/// One boolean property as a compact cell: its label, then a switch at the right. It takes the states a
/// `PropertyRow` takes (selected, changed with ↶, a problem, disabled, read-only, inherited) in a 30 px cell with a
/// 2 px state bar on its left edge. At rest each cell sits flush and borderless on its section surface like a
/// `PropertyRow`, with full-ink labels on set flags, a subtle whisper on hover, and washes only for selection, changes
/// or problems. A press on the cell selects it; the switch (or Space on it) toggles.
///
/// # Use when
/// A section's on/off properties, several across in a [`FlagGrid`].
/// # Don't use when
/// A toggle among other kinds of values down a form: use a `PropertyRow` with a `Checkbox`. A setting in a dialog:
/// use `Checkbox`.
/// # Example
/// ```ignore
/// FlagCell::new("hero", "Hero asset", on)
///     .tip("heroAsset", "Keeps the highest LOD at any distance.", "0")
///     .changed("Off")
///     .on_undo(undo)
///     .on_toggle(|on, window, cx| …)
/// ```
#[derive(IntoElement)]
pub struct FlagCell {
    id: ElementId,
    label: SharedString,
    checked: bool,
    tip: Option<SharedString>,
    inherited: bool,
    parent_value: Option<SharedString>,
    was: Option<SharedString>,
    problem: Option<SharedString>,
    disabled: Option<SharedString>,
    /// Disabled because the whole asset is read-only: no ⊘ mark, the reason is the switch's tooltip.
    read_only: bool,
    selected: bool,
    handle: Option<FocusHandle>,
    on_undo: Option<Handler>,
    on_use_parent: Option<Handler>,
    on_hint: Option<Handler>,
    on_select: Option<Handler>,
    on_toggle: Option<ToggleHandler>,
    menu: Vec<MenuEntry>,
}

impl FlagCell {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Self {
        FlagCell {
            id: id.into(),
            label: label.into(),
            checked,
            tip: None,
            inherited: false,
            parent_value: None,
            was: None,
            problem: None,
            disabled: None,
            read_only: false,
            selected: false,
            handle: None,
            on_undo: None,
            on_use_parent: None,
            on_hint: None,
            on_select: None,
            on_toggle: None,
            menu: Vec::new(),
        }
    }
    /// The label's tooltip: the GDT key, what it does, and its default (`(empty)` when that's empty).
    pub fn tip(mut self, key: impl Into<SharedString>, description: impl Into<SharedString>, default: impl Into<SharedString>) -> Self {
        let (key, description, default) = (key.into(), description.into(), default.into());
        let default = if default.is_empty() { SharedString::from("(empty)") } else { default };
        self.tip = Some(if description.is_empty() {
            format!("{key}\n\nDefault: {default}").into()
        } else {
            format!("{key}\n\n{description}\n\nDefault: {default}").into()
        });
        self
    }
    /// A last paragraph on the label's tooltip, after the default. Call it after [`Self::tip`].
    pub fn tip_note(mut self, note: impl Into<SharedString>) -> Self {
        let note = note.into();
        if !note.is_empty() {
            self.tip = Some(match self.tip.take() {
                Some(tip) => format!("{tip}\n\n{note}").into(),
                None => note,
            });
        }
        self
    }
    /// The value comes from the parent chain, not the asset itself: the label goes quiet and its tooltip says so.
    pub fn inherited(mut self, inherited: bool) -> Self {
        self.inherited = inherited;
        self
    }
    /// The value changed this session: a caution bar, and ↶ when `on_undo` is set. `was` is the old value, for ↶'s
    /// tooltip ("On", "Off").
    pub fn changed(mut self, was: impl Into<SharedString>) -> Self {
        self.was = Some(was.into());
        self
    }
    /// ↶ "Undo change (was X)": shown while the cell has a change (see [`Self::changed`]).
    pub fn on_undo(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_undo = Some(Rc::new(handler));
        self
    }
    /// What the parent holds, for ↑'s tooltip ("Overrides parent value: X").
    pub fn parent_value(mut self, value: impl Into<SharedString>) -> Self {
        self.parent_value = Some(value.into());
        self
    }
    /// ↑ "Use the parent's value": shown when the cell overrides its parent and hasn't changed this session.
    pub fn on_use_parent(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_use_parent = Some(Rc::new(handler));
        self
    }
    /// The pointer came to the cell's ⊘ mark: the app may work out what enables the flag.
    pub fn on_hint(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_hint = Some(Rc::new(handler));
        self
    }
    /// The cell's right-click menu; no entries, no menu. A right press selects the cell too (see [`Self::on_select`]).
    pub fn menu(mut self, entries: Vec<MenuEntry>) -> Self {
        self.menu = entries;
        self
    }
    /// What's wrong with the value: a danger bar and ⚠, with this as its tooltip.
    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }
    /// The property can't be toggled, and why (⊘, with the reason as its tooltip).
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }
    /// The whole asset is read-only, and why: disabled like [`Self::disabled`], but with no ⊘ on every cell; the
    /// reason is the switch's tooltip.
    pub fn read_only(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self.read_only = true;
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// A press anywhere on the cell selects it.
    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
    /// The switch's keyboard target, when the app needs to move the keyboard here itself.
    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.handle = Some(handle);
        self
    }
    /// The switch was flipped (a click on it, or Space while it has the keyboard): the value it should take.
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl FlagCell {
    /// The label's ink: quiet when disabled; full when the cell wants a look (selected, changed, a problem); quiet for
    /// an inherited value; full for a flag that is on, so the set ones stand out across a grid; muted otherwise.
    fn label_fg(&self) -> Fg {
        if self.disabled.is_some() {
            Fg::Subtle
        } else if self.selected || self.was.is_some() || self.problem.is_some() {
            Fg::Default
        } else if self.inherited {
            Fg::Subtle
        } else if self.checked {
            Fg::Default
        } else {
            Fg::Muted
        }
    }

    /// The label's tooltip, with the inherited line when the value comes from the parent chain.
    fn label_tip(&self) -> Option<SharedString> {
        match (self.tip.clone(), self.inherited) {
            (Some(tip), true) => Some(SharedString::from(format!("{tip}\n\n{INHERITED}"))),
            (None, true) => Some(SharedString::from(INHERITED)),
            (tip, false) => tip,
        }
    }
}

impl RenderOnce for FlagCell {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let forced = crate::theme::forced_colors(cx);
        let changed = self.was.is_some();
        let has_problem = self.problem.is_some();
        // A problem outranks a change on the bar; the selection's wash outranks both, as on a property row.
        let bar = if has_problem {
            Some(p.danger)
        } else if changed {
            Some(p.caution)
        } else if self.selected {
            Some(p.accent)
        } else {
            None
        };
        let wash = if self.selected {
            Some(p.accent.with_alpha(SELECTED_WASH))
        } else if has_problem {
            Some(p.danger.with_alpha(PROBLEM_WASH))
        } else if changed {
            Some(p.caution.with_alpha(CHANGED_WASH))
        } else {
            None
        };
        let interactive = self.disabled.is_none() && (self.on_toggle.is_some() || self.on_select.is_some());

        let mut label = div()
            .id("label")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .child(text(Text::Body, self.label.clone()).fg(self.label_fg()).truncate());
        // Keep the marks and restore action outside this target. Keyboard activation stays on
        // the single labelled checkbox so Tab visits the flag once.
        if self.disabled.is_none() && let Some(toggle) = self.on_toggle.clone() {
            let next = !self.checked;
            label = label.cursor_pointer().on_click(move |_, window, cx| toggle(next, window, cx));
        }
        if let Some(tip) = self.label_tip() {
            label = label.tooltip(super::tip(tip));
        }

        let mark = match (self.problem, self.disabled.clone().filter(|_| !self.read_only)) {
            (Some(problem), _) => Some((Icon::Warning, p.danger, problem, None)),
            (None, Some(reason)) => Some((Icon::Ban, p.subtle, reason, self.on_hint)),
            (None, None) => None,
        };
        let mark = mark.map(|(icon, color, note, hint)| {
            let mut slot = div()
                .id("mark")
                .role(Role::Image)
                .aria_label(note.clone())
                .test_support()
                .flex_none()
                .text_color(color.hsla())
                .tooltip(super::tip(note))
                .child(icon.small());
            if let Some(hint) = hint {
                slot = slot.on_hover(move |hovered, window, cx| {
                    if *hovered {
                        hint(window, cx);
                    }
                });
            }
            slot
        });

        let undo = if changed {
            if let Some(undo) = self.on_undo {
                let was = self.was.clone().unwrap_or_default();
                let was = if was.is_empty() { SharedString::from("(empty)") } else { was };
                Some(
                    IconButton::new("undo", Icon::Undo, format!("Undo change (was {was})"))
                        .size(ControlSize::Compact)
                        .on_click(move |_, window, cx| undo(window, cx)),
                )
            } else {
                None
            }
        } else {
            None
        };

        let use_parent = if !changed {
            if let Some(use_parent) = self.on_use_parent {
                let parent_tip = match &self.parent_value {
                    Some(v) if v.is_empty() => SharedString::from("Overrides parent value: (empty)\nClick to revert to the inherited value."),
                    Some(v) => SharedString::from(format!("Overrides parent value: {v}\nClick to revert to the inherited value.")),
                    None => SharedString::from("Use the parent's value"),
                };
                Some(
                    IconButton::new("use-parent", Icon::ArrowUp, parent_tip)
                        .size(ControlSize::Compact)
                        .on_click(move |_, window, cx| use_parent(window, cx)),
                )
            } else {
                None
            }
        } else {
            None
        };

        let mut switch = Checkbox::new((self.id.clone(), "sw"), self.label.clone(), self.checked)
            .switch()
            .label_hidden()
            .accessible_name(self.label.clone());
        if let Some(handle) = self.handle {
            switch = switch.focus_handle(handle);
        }
        if let Some(reason) = self.disabled.clone() {
            switch = switch.disabled(reason);
        }
        if let Some(handler) = self.on_toggle {
            switch = switch.on_toggle(move |on, window, cx| handler(on, window, cx));
        }
        let mut switch_slot = div().id("switch").flex_none().child(switch);
        if let Some(reason) = self.disabled.filter(|_| self.read_only) {
            switch_slot = switch_slot.tooltip(super::tip(reason));
        }

        let mut bar_el = div().absolute().left_0().top(px(CELL_BAR_INSET)).bottom(px(CELL_BAR_INSET)).w(px(2.));
        if let Some(color) = bar {
            bar_el = bar_el.bg(color.hsla());
        }

        // Flush and borderless on the section surface at rest (matching `PropertyRow`). Selection, change or problem
        // state adds a wash and left bar; hover adds a faint whisper; a contrast theme marks selection with a border.
        let mut cell = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.label)
            .aria_selected(self.selected)
            .test_support()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(CELL_HEIGHT))
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .px(Space::S2_5.px())
            .rounded(Radius::Sm.px())
            .child(bar_el)
            .child(label)
            .children(mark)
            .children(undo)
            .children(use_parent)
            .child(switch_slot);
        if forced {
            if self.selected {
                cell = cell.border_1().border_color(p.accent.hsla());
            }
        } else {
            match wash {
                Some(wash) => cell = cell.bg(wash.hsla()),
                None => {
                    if interactive {
                        let whisper = p.hover.with_alpha(HOVER_ALPHA).hsla();
                        cell = cell.hover(move |s| s.bg(whisper));
                    }
                }
            }
        }
        if let Some(select) = self.on_select {
            if !self.menu.is_empty() {
                let select = select.clone();
                cell = cell.on_mouse_down(MouseButton::Right, move |_, window, cx| select(window, cx));
            }
            cell = cell.on_mouse_down(MouseButton::Left, move |_, window, cx| select(window, cx));
        }
        if self.menu.is_empty() { cell.into_any_element() } else { cell.context_menu(Rc::new(self.menu)).into_any_element() }
    }
}

#[cfg(test)]
mod tests {
    use super::FlagCell;
    use crate::theme::Fg;

    #[test]
    fn a_label_is_full_ink_when_on_or_in_a_state_and_quiet_when_disabled_or_inherited() {
        let is = |cell: FlagCell, fg: Fg| matches!((cell.label_fg(), fg), (Fg::Default, Fg::Default) | (Fg::Muted, Fg::Muted) | (Fg::Subtle, Fg::Subtle));
        assert!(is(FlagCell::new("c", "Hero asset", false), Fg::Muted));
        assert!(is(FlagCell::new("c", "Hero asset", true), Fg::Default));
        assert!(is(FlagCell::new("c", "Hero asset", true).inherited(true), Fg::Subtle), "inherited is quieter than set");
        assert!(is(FlagCell::new("c", "Hero asset", false).inherited(true).changed("On"), Fg::Default), "a change lifts the label");
        assert!(is(FlagCell::new("c", "Hero asset", true).selected(true).disabled("Stock asset."), Fg::Subtle), "disabled stays quiet");
    }

    #[test]
    fn the_tooltip_is_key_description_default_then_the_note_then_the_inherited_line() {
        let cell = FlagCell::new("c", "Hero asset", false).tip("heroAsset", "Keeps LOD 0.", "").tip_note("From the X extension.").inherited(true);
        assert_eq!(
            cell.label_tip().as_deref(),
            Some("heroAsset\n\nKeeps LOD 0.\n\nDefault: (empty)\n\nFrom the X extension.\n\nInherited — matches the parent chain value.")
        );
        assert_eq!(FlagCell::new("c", "Hero asset", false).label_tip(), None);
    }
}
