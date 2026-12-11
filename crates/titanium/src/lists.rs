//! Rows for tool windows and dialogs: a status `Glyph`, a selectable `ListRow`, and the `Banner` with its `CheckRow`s
//! (Publish preflight, Setup Doctor, Components). Long lists go in `VirtualList`.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    AppContext as _, Context, Render, StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};

use gpui_kit::prelude::FluentBuilder as _;

use crate::button::Button;
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::menu_view::ContextMenuExt as _;
use crate::theme::{Fg, Intent, Kind, Theme};
use crate::tokens::{Radius, Space, Text};

type RowClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// Which handler a click on a row runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickKind {
    /// The ordinary click: select. A double-click's first click is one too, so selection never waits for the second.
    Single,
    /// The second click of a double-click (GPUI's `click_count` of 2), when the row has a double-click handler.
    Double,
}

/// Which handler a click with GPUI's `click_count` runs. Without a double-click handler every click is single, so a row that
/// only has `on_click` behaves as it always did.
pub(crate) fn click_kind(click_count: usize, has_double: bool) -> ClickKind {
    if has_double && click_count == 2 { ClickKind::Double } else { ClickKind::Single }
}

/// What a dragged item carries inside the app: a type name the drop tests (a browser's mime, `radiant/x-fx`) and its text.
/// A `ListRow` with `.drag` starts one; an `ItemDrop` takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemDrag {
    pub mime: SharedString,
    pub text: SharedString,
}

impl ItemDrag {
    pub fn new(mime: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        ItemDrag { mime: mime.into(), text: text.into() }
    }
}

/// The text under the pointer while an item is dragged, on a small chip lifted off the bench.
struct ItemGhost(SharedString);

impl Render for ItemGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::elevation::Elevate as _;
        div()
            .px(Space::S2.px())
            .py(Space::S0_5.px())
            .elevated(crate::elevation::Elevation::Popover, cx)
            .child(crate::primitives::text(Text::Caption, self.0.clone()))
    }
}

/// Starts an `ItemDrag` from any element (a row, a thumbnail tile): the ghost is the payload's text.
pub fn item_drag<E: StatefulInteractiveElement>(el: E, payload: ItemDrag) -> E {
    el.on_drag(payload, |d, _, _, cx| cx.new(|_| ItemGhost(d.text.clone())))
}

type ItemDropHandler = Rc<dyn Fn(&ItemDrag, &mut Window, &mut App)>;

/// An area that takes the `ItemDrag`s whose mime it accepts (a view that takes browser items). Drags of other mimes pass over it.
///
/// # Use when
/// Items dragged out of a list land on a surface (a viewport, another list).
/// # Don't use when
/// Files from Explorer: use `DropZone`.
/// # Example
/// ```ignore
/// ItemDrop::new("view-drop", view).accepts(&["radiant/x-fx"]).on_drop(|drag, w, cx| …)
/// ```
#[derive(IntoElement)]
pub struct ItemDrop {
    id: ElementId,
    child: AnyElement,
    accepts: Vec<SharedString>,
    on_drop: Option<ItemDropHandler>,
}

impl ItemDrop {
    pub fn new(id: impl Into<ElementId>, child: impl IntoElement) -> Self {
        ItemDrop { id: id.into(), child: child.into_any_element(), accepts: Vec::new(), on_drop: None }
    }
    /// The mimes it takes; none, it takes every drag.
    pub fn accepts(mut self, mimes: &[&str]) -> Self {
        self.accepts = mimes.iter().map(|m| SharedString::from((*m).to_owned())).collect();
        self
    }
    pub fn on_drop(mut self, handler: impl Fn(&ItemDrag, &mut Window, &mut App) + 'static) -> Self {
        self.on_drop = Some(Rc::new(handler));
        self
    }
    /// Whether a drop of `drag` reaches the handler.
    pub fn takes(accepts: &[SharedString], drag: &ItemDrag) -> bool {
        accepts.is_empty() || accepts.contains(&drag.mime)
    }
}

impl RenderOnce for ItemDrop {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut zone = div().id(self.id).size_full().flex().flex_col().child(self.child);
        if let Some(handler) = self.on_drop {
            let accepts = self.accepts;
            zone = zone.on_drop(move |drag: &ItemDrag, window, cx| {
                if ItemDrop::takes(&accepts, drag) {
                    handler(drag, window, cx);
                }
            });
        }
        zone
    }
}

/// An icon in an intent colour that says a state: a finding's severity, a job's status.
///
/// # Use when
/// A row or label needs its state at a glance; the label is the tooltip and the accessible name.
/// # Don't use when
/// The state is the only colour on a large surface: use a `Banner` or `StatusPill`.
/// # Example
/// ```ignore
/// Glyph::new(Icon::Error, Some(Intent::Danger), "Blocker")
/// ```
#[derive(IntoElement)]
pub struct Glyph {
    icon: Icon,
    code: Option<SharedString>,
    intent: Option<Intent>,
    kind: Option<Kind>,
    label: SharedString,
}

impl Glyph {
    /// An icon in an intent colour; `label` ("" for none) is its tooltip and accessible name.
    pub fn new(icon: Icon, intent: Option<Intent>, label: impl Into<SharedString>) -> Self {
        Glyph { icon, code: None, intent, kind: None, label: label.into() }
    }

    /// A 2-character micro-code tile tinted by an asset family (`Kind`); `label` is its tooltip and accessible name.
    pub fn code(code: impl Into<SharedString>, kind: Option<Kind>, label: impl Into<SharedString>) -> Self {
        Glyph { icon: Icon::Tag, code: Some(code.into()), intent: None, kind, label: label.into() }
    }

    /// Tint the glyph with an asset family's hue (`Kind`) instead of an intent or neutral grey.
    pub fn kind(mut self, kind: Option<Kind>) -> Self {
        self.kind = kind;
        self
    }

    /// A check's outcome: each status has one glyph and one colour.
    pub fn status(status: CheckStatus) -> Self {
        let (icon, intent, label) = match status {
            CheckStatus::Passed => (Icon::Check, Some(Intent::Positive), "Found"),
            CheckStatus::Missing => (Icon::Close, Some(Intent::Danger), "Missing"),
            CheckStatus::Optional => (Icon::Minus, None, "Optional"),
            CheckStatus::Warning => (Icon::Warning, Some(Intent::Caution), "Needs attention"),
            CheckStatus::Unknown => (Icon::Search, None, "Not checked yet"),
        };
        Glyph::new(icon, intent, label)
    }

    /// Says what the glyph means here ("Missing (required)").
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }
}

/// What a check found (Setup Doctor, First Run).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    /// In place (green check).
    Passed,
    /// A required item is missing (rose cross): it blocks.
    Missing,
    /// An optional item is missing (muted dash): it doesn't block.
    Optional,
    /// Found, but something needs attention (amber triangle).
    Warning,
    /// Not checked yet (muted).
    Unknown,
}

impl RenderOnce for Glyph {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let forced = crate::theme::forced_colors(cx);
        let color = self.kind.map(|k| p.kind(k)).or_else(|| self.intent.map(|i| p.intent(i))).unwrap_or(p.subtle);
        let label = self.label.clone();
        let (body, width) = match self.code {
            Some(code) => (crate::icon::code_badge(code, color, forced), 16.),
            None => (self.icon.small().into_any_element(), 14.),
        };
        let el = div()
            .id(SharedString::from(format!("glyph-{}", self.label)))
            .role(Role::Image)
            .aria_label(self.label.clone())
            .flex_none()
            .w(px(width))
            .h(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(color.hsla())
            .child(body);
        if label.is_empty() {
            el
        } else {
            el.tooltip(move |window, cx| crate::tooltip::view(label.clone(), window, cx))
        }
    }
}

/// One row of a list: a leading glyph, a title, a dim detail line, and trailing cells or buttons. A selected row
/// takes the accent wash and a bar at its left edge; a row under the pointer, a faint neutral.
///
/// # Use when
/// A list of items the user picks or acts on (export queue, findings, gallery images).
/// # Don't use when
/// The list is a tree with columns: use `TreeTable`.
/// # Example
/// ```ignore
/// ListRow::new(("job", i), "a.xmodel_bin").detail("C:\\exports").leading(glyph).selected(true)
/// ```
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    title: SharedString,
    mono: bool,
    italic: bool,
    detail: Option<SharedString>,
    /// The category dot's column, reserved when set (`Some(None)`: a row of a kindless type keeps its title aligned).
    kind: Option<Option<Kind>>,
    leading: Option<AnyElement>,
    trailing: Vec<AnyElement>,
    selected: bool,
    dimmed: bool,
    compact: bool,
    tooltip: Option<SharedString>,
    title_width: Option<f32>,
    on_click: Option<RowClick>,
    on_double_click: Option<RowClick>,
    menu: Vec<MenuEntry>,
    drag: Option<ItemDrag>,
}

impl ListRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        ListRow {
            id: id.into(),
            title: title.into(),
            mono: false,
            italic: false,
            detail: None,
            kind: None,
            leading: None,
            trailing: Vec::new(),
            selected: false,
            dimmed: false,
            compact: false,
            tooltip: None,
            title_width: None,
            on_click: None,
            on_double_click: None,
            menu: Vec::new(),
            drag: None,
        }
    }
    /// The title column is `width` px wide (the first column of a [`crate::ColumnHeader`] the user can drag), so the trailing cells line up under the header's
    /// other columns. Without it the title takes what the trailing cells leave.
    pub fn title_width(mut self, width: f32) -> Self {
        self.title_width = Some(width);
        self
    }
    /// The row can be dragged out, carrying `payload` (a browser item onto a view). `None`, it cannot.
    pub fn drag(mut self, payload: Option<ItemDrag>) -> Self {
        self.drag = payload;
        self
    }
    /// The row's right-click menu (a browser item's Toggle Favorite). No entries, no menu.
    pub fn menu(mut self, entries: Vec<MenuEntry>) -> Self {
        self.menu = entries;
        self
    }
    /// A tooltip for the whole row (a recent asset's name and full path).
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
    /// The item is there but has nothing to show right now (a section the filter emptied): its title goes quiet.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
    /// A row of its own height (24 px, 38 with a detail line), for a short list in a stack (a rail of sections,
    /// the Inspector's links) rather than a `VirtualList`,
    /// whose rows take the list's row height.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// The title in the data face (file names).
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// The title slanted: a shipped thing that isn't the user's (Apex's stock aliases).
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    /// The category dot before the title (an asset's kind), as tabs and the Explorer's rows show it. `None` keeps the
    /// dot's column empty, so a list mixing kinds and kindless rows lines its titles up.
    pub fn kind(mut self, kind: Option<Kind>) -> Self {
        self.kind = Some(kind);
        self
    }
    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_any_element());
        self
    }
    /// A trailing cell: a dim value ("3.4 KB"), or a button.
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing.push(trailing.into_any_element());
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
    /// Runs on the second click of a double-click (an Error Report row opening its details). The first click still runs
    /// `on_click`, so the row is selected before it is opened.
    pub fn on_double_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_double_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let title_style = if self.mono { Text::Mono } else { Text::Body };
        let has_detail = self.detail.is_some();
        let hover = crate::primitives::whisper(cx);
        let mut row = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.title.clone())
            .aria_selected(self.selected)
            .test_support()
            .flex()
            .items_center()
            .gap(Space::S3.px())
            .w_full()
            .px(Space::S3.px())
            .rounded(Radius::Sm.px())
            .children(self.kind.map(|k| {
                let dot = div().flex_none().size(px(6.));
                match k {
                    Some(k) => dot.bg(p.kind(k).hsla()),
                    None => dot,
                }
            }))
            .children(self.leading)
            .child(
                match self.title_width {
                    Some(w) => div().flex_none().w(px(w)),
                    None => div().flex_1(),
                }
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(1.))
                    .child({
                        let title = crate::primitives::text(title_style, self.title).fg(if self.dimmed { Fg::Subtle } else { Fg::Default }).truncate();
                        if self.italic { title.italic() } else { title }
                    })
                    .children(self.detail.map(|d| crate::primitives::text(Text::Caption, d).fg(Fg::Muted).truncate())),
            )
            .children(self.trailing);
        row = if self.compact { row.flex_none().h(px(if has_detail { 38. } else { 24. })) } else { row.h_full() };
        if self.selected {
            // The bar is what reaches 3:1 against the pane in every theme; the wash only says it softly. Laid over the
            // row's padding, so selecting moves nothing.
            row = row
                .relative()
                .bg(crate::primitives::selection_wash(cx))
                .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).rounded_l(Radius::Sm.px()).bg(p.accent.hsla()));
        } else {
            row = row.hover(move |s| s.bg(hover));
        }
        if self.on_click.is_some() || self.on_double_click.is_some() {
            let (single, double) = (self.on_click, self.on_double_click);
            let has_double = double.is_some();
            row = row.cursor_pointer().on_click(move |event, window, cx| {
                let handler = match click_kind(event.click_count(), has_double) {
                    ClickKind::Double => &double,
                    ClickKind::Single => &single,
                };
                if let Some(handler) = handler {
                    handler(window, cx);
                }
            });
        }
        if let Some(tip) = self.tooltip {
            row = row.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
        }
        if let Some(payload) = self.drag {
            row = item_drag(row, payload);
        }
        if self.menu.is_empty() { row.into_any_element() } else { row.context_menu(Rc::new(self.menu)).into_any_element() }
    }
}

/// One preflight row: severity glyph, a bold title, the sentence, and up to two fix buttons.
///
/// # Use when
/// A checklist row with a fix (Publish preflight, Setup Doctor).
/// # Don't use when
/// The row only reports: use `ListRow`.
/// # Example
/// ```ignore
/// CheckRow::new(("check", i), glyph, "Steam", "Steam isn't running.").action(Button::new("retry", "Try again"))
/// ```
#[derive(IntoElement)]
pub struct CheckRow {
    id: ElementId,
    glyph: Glyph,
    title: SharedString,
    detail: SharedString,
    tooltip: Option<SharedString>,
    mono: bool,
    actions: Vec<Button>,
}

impl CheckRow {
    pub fn new(id: impl Into<ElementId>, glyph: Glyph, title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        CheckRow { id: id.into(), glyph, title: title.into(), detail: detail.into(), tooltip: None, mono: false, actions: Vec::new() }
    }
    /// The detail is a path or a name: mono, one line, cut at the end.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// The technical detail (a path, Steam's words), on hover over the sentence.
    pub fn tooltip(mut self, tooltip: Option<impl Into<SharedString>>) -> Self {
        self.tooltip = tooltip.map(Into::into);
        self
    }
    pub fn action(mut self, button: Button) -> Self {
        self.actions.push(button);
        self
    }
}

impl RenderOnce for CheckRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let detail_text = if self.mono {
            crate::primitives::text(Text::MonoSmall, self.detail).fg(Fg::Subtle).truncate()
        } else {
            crate::primitives::text(Text::Caption, self.detail).fg(Fg::Muted)
        };
        let mut detail = div().id("detail").min_w_0().child(detail_text);
        if let Some(tip) = self.tooltip {
            detail = detail.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
        }
        div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.title.clone())
            .test_support()
            .flex()
            .items_center()
            .gap(Space::S3.px())
            .py(Space::S2.px())
            .border_t_1()
            .border_color(p.border.hsla())
            .child(self.glyph)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(crate::primitives::text(Text::BodyStrong, self.title))
                    .child(detail),
            )
            .children(self.actions)
    }
}

/// A tinted summary over a list of `CheckRow`s, collapsible when nothing in it needs action.
///
/// # Use when
/// A dialog's preflight: one line that says whether the work can go ahead, with the rows that say why.
/// # Don't use when
/// A single transient message: use the dialog's inline status.
/// # Example
/// ```ignore
/// Banner::new("preflight", Intent::Danger, Icon::Error, "Can't publish · 1 issue to fix").rows(rows)
/// ```
#[derive(IntoElement)]
pub struct Banner {
    id: ElementId,
    intent: Intent,
    icon: Icon,
    summary: SharedString,
    message: Option<SharedString>,
    rows: Vec<AnyElement>,
    show_rows: bool,
    toggle: Option<(bool, RowClick)>,
    tooltip: Option<SharedString>,
    trailing: Vec<AnyElement>,
}

impl Banner {
    pub fn new(id: impl Into<ElementId>, intent: Intent, icon: Icon, summary: impl Into<SharedString>) -> Self {
        Banner { id: id.into(), intent, icon, summary: summary.into(), message: None, rows: Vec::new(), show_rows: true, toggle: None, tooltip: None, trailing: Vec::new() }
    }
    /// The reason under the summary ("Dragon isn't installed…").
    pub fn message(mut self, message: impl Into<SharedString>) -> Self {
        self.message = Some(message.into());
        self
    }
    /// Technical detail shown on hover instead of under the summary (an exception's words).
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
    pub fn rows(mut self, rows: Vec<AnyElement>, show: bool) -> Self {
        self.rows = rows;
        self.show_rows = show;
        self
    }
    /// Controls at the end of the summary's line (a message's action and its dismiss button), so a one-line message
    /// is one line high.
    pub fn trailing(mut self, child: impl IntoElement) -> Self {
        self.trailing.push(child.into_any_element());
        self
    }
    /// A Show/Hide details toggle; `expanded` says which way it points.
    pub fn toggle(mut self, expanded: bool, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.toggle = Some((expanded, Rc::new(handler)));
        self
    }
}

impl RenderOnce for Banner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let color = p.intent(self.intent);
        let toggle = self.toggle.map(|(expanded, handler)| {
            let (icon, label) = if expanded { (Icon::ChevronDown, "Hide details") } else { (Icon::ChevronRight, "Show details") };
            crate::button::IconButton::new("banner-toggle", icon, label)
                .kind(crate::button::ButtonKind::Ghost)
                .on_click(move |_, window, cx| handler(window, cx))
        });
        let tip = self.tooltip.clone();
        let base = div().id(self.id).role(Role::Group).aria_label(self.summary.clone()).test_support();
        let base = match tip {
            Some(tip) => base.tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx)),
            None => base,
        };
        // A quiet tint and edge in the intent: the icon and the words carry it. Under a contrast theme, the edge alone.
        let forced = crate::theme::forced_colors(cx);
        base.flex()
            .flex_col()
            .rounded(Radius::Sm.px())
            .border_1()
            .border_color(if forced { color.hsla() } else { color.with_alpha(0.32).hsla() })
            .when(!forced, |d| d.bg(color.with_alpha(0.07).hsla()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::S3.px())
                    .min_h(px(40.))
                    .pl(Space::S4.px())
                    .pr(Space::S2.px())
                    .child(div().text_color(color.hsla()).child(self.icon.view()))
                    .child(
                        div()
                            .flex_1()
                            // The text gives way (and wraps) before the controls after it are pushed out of the box.
                            .min_w_0()
                            .py(Space::S2.px())
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(crate::primitives::text(Text::BodyStrong, self.summary))
                            .children(self.message.map(|m| crate::primitives::text(Text::Caption, m).fg(Fg::Muted))),
                    )
                    .children(toggle)
                    .children((!self.trailing.is_empty()).then(|| div().flex().flex_none().items_center().gap(Space::S1.px()).children(self.trailing))),
            )
            .children(
                (self.show_rows && !self.rows.is_empty())
                    .then(|| div().flex().flex_col().px(Space::S4.px()).pb(Space::S2.px()).children(self.rows)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_drop_takes_only_the_mimes_it_accepts() {
        let fx = ItemDrag::new("radiant/x-fx", "dirt/puff");
        let accepts = vec![SharedString::from("radiant/x-fx"), SharedString::from("radiant/x-prefab")];
        assert!(ItemDrop::takes(&accepts, &fx));
        assert!(!ItemDrop::takes(&accepts, &ItemDrag::new("radiant/x-material", "caulk")));
        assert!(ItemDrop::takes(&[], &fx), "no list takes every drag");
    }

    #[test]
    fn the_first_click_selects_and_the_second_opens() {
        assert_eq!(click_kind(1, true), ClickKind::Single);
        assert_eq!(click_kind(2, true), ClickKind::Double);
        // A row with no double-click handler never loses its second click.
        assert_eq!(click_kind(2, false), ClickKind::Single);
        // Past the second click it is a single again (a triple-click re-selects).
        assert_eq!(click_kind(3, true), ClickKind::Single);
        assert_eq!(click_kind(0, true), ClickKind::Single);
    }
}
