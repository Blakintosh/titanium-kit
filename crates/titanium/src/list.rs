//! L3 `VirtualList`: a list that renders only its visible rows, for collections over 100 items.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, StatefulInteractiveElement, ParentElement, RenderOnce, Role, SharedString, Styled,
    TestSupportExt, UniformListScrollHandle, Window, div, px, uniform_list,
};

use crate::menu::MenuEntry;
use crate::menu_view::{MenuSource, area_menu};
use crate::theme::Theme;
use crate::tokens::Text;

/// Frames a virtualised list with the vertical scrollbar every scrolling list in Titanium shows. It stays visible
/// while the rows overflow (Windows lists don't hide theirs), and drags or pages like any scrollbar.
///
/// The track is also an accessible scroll bar whose value says where the list is ("fits", or "120 of 1840 px"),
/// which screen readers announce and Chase scenarios check.
pub(crate) fn with_scrollbar(list: impl IntoElement, scroll: &UniformListScrollHandle) -> gpui_kit::Div {
    with_marked_scrollbar(list, scroll, Vec::new())
}

/// [`with_scrollbar`] with marks on the track: each `(at, colour)` is a tick `at` of the way down (0 top, 1 bottom).
pub(crate) fn with_marked_scrollbar(list: impl IntoElement, scroll: &UniformListScrollHandle, marks: Vec<(f32, gpui_kit::Hsla)>) -> gpui_kit::Div {
    let ticks = marks.into_iter().map(|(at, color)| {
        div().absolute().right(px(1.)).w(px(8.)).h(px(3.)).rounded(px(1.)).bg(color).top(gpui_kit::relative(at.clamp(0.0, 0.995)))
    });
    div()
        .relative()
        .size_full()
        .flex_1()
        .min_h(px(0.))
        .child(list)
        .child(scroll_track(scroll))
        // The marks sit on the track, under the thumb.
        .child(div().absolute().top_0().right_0().bottom_0().w(px(10.)).children(ticks))
        .child(Scrollbar::vertical(scroll).mode(ScrollbarMode::Always))
}

/// The track and thumb of [`with_scrollbar`] for a box that sizes itself (a menu): laid over the nearest `relative`
/// parent, along its right edge. The parent keeps its content clear of the bar.
pub(crate) fn scrollbar_over<H: ScrollbarHandle + Clone>(scroll: &H) -> [AnyElement; 2] {
    [scroll_track(scroll).into_any_element(), Scrollbar::vertical(scroll).mode(ScrollbarMode::Always).into_any_element()]
}

/// The accessible track under the thumb: a `ScrollBar` valued at where the content is.
fn scroll_track<H: ScrollbarHandle>(scroll: &H) -> impl IntoElement {
    div()
        .id("scrollbar")
        .absolute()
        .top_0()
        .right_0()
        .bottom_0()
        .w(px(10.))
        .role(Role::ScrollBar)
        .aria_label("Vertical scroll bar")
        .aria_value(scroll_position(scroll))
        .test_support()
}

/// A mark on a list's scrollbar track: `at` is how far down the list (0 top, 1 bottom), drawn in `intent`'s colour
/// (caution: changed, danger: problems).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMark {
    pub at: f32,
    pub intent: crate::theme::Intent,
}

/// How many rows of `row_height` the list shows at once, at least 1: Page Up and Page Down move by this.
pub fn rows_per_page(scroll: &UniformListScrollHandle, row_height: f32) -> usize {
    let visible = f32::from(scroll.viewport_bounds().size.height);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = (visible / row_height.max(1.)).floor() as usize;
    rows.max(1)
}

/// "fits" when every row is visible, otherwise how far down the list is: "120 of 1840 px". It reads the last
/// frame's layout, which is what is on screen.
fn scroll_position<H: ScrollbarHandle>(scroll: &H) -> SharedString {
    let viewport = scroll.viewport_bounds().size.height;
    let content = scroll.content_size().height;
    let range = content - viewport;
    if range <= px(0.5) {
        return "fits".into();
    }
    let down = -scroll.offset().y;
    format!("{:.0} of {:.0} px", f32::from(down.max(px(0.))), f32::from(range)).into()
}

type RowBuilder = Rc<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement>>;

/// How tall a list inside a dialog is. Lists in panels fill their parent instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListHeight {
    /// Fill the parent.
    Fill,
    /// 240 px: a short list in a dialog (Setup Doctor's checks).
    Short,
    /// 320 px: the main list of a dialog (the launch config's dvars).
    Medium,
    /// 380 px: a scroll area of notes in a popup (Apex's What's new).
    Tall,
}

impl ListHeight {
    pub(crate) fn px_or_none(self) -> Option<f32> {
        self.px()
    }

    fn px(self) -> Option<f32> {
        match self {
            ListHeight::Fill => None,
            ListHeight::Short => Some(240.),
            ListHeight::Medium => Some(320.),
            ListHeight::Tall => Some(380.),
        }
    }
}

/// A fixed height for every row, when rows shouldn't take the first row's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowHeight {
    /// 32 px: a title only.
    Single,
    /// 44 px: a title and a detail line.
    Double,
}

/// A virtualised list of rows of one height (the first row's). Rows come from a builder called with the visible
/// range, so a list of 10,000 rows costs what its visible rows cost.
///
/// # Use when
/// A collection can pass 100 items: search results, a dvar catalogue, asset lists.
/// # Don't use when
/// The list is short and fixed (use a `vstack`), it needs columns (use `DataTable`), or it's a tree (use `TreeTable`).
/// # Example
/// ```ignore
/// VirtualList::new("dvars", rows.len(), &scroll, move |range, _, cx| range.map(|i| row(i, cx)).collect())
///     .empty("No dvars set. Search above to add one.")
/// ```
#[derive(IntoElement)]
pub struct VirtualList {
    id: ElementId,
    count: usize,
    scroll: UniformListScrollHandle,
    rows: RowBuilder,
    height: ListHeight,
    empty: Option<SharedString>,
    label: Option<SharedString>,
    row_height: Option<RowHeight>,
    menu: Option<MenuSource>,
}

impl VirtualList {
    pub fn new(
        id: impl Into<ElementId>,
        count: usize,
        scroll: &UniformListScrollHandle,
        rows: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
    ) -> Self {
        VirtualList {
            id: id.into(),
            count,
            scroll: scroll.clone(),
            rows: Rc::new(rows),
            height: ListHeight::Fill,
            empty: None,
            label: None,
            row_height: None,
            menu: None,
        }
    }

    pub fn height(mut self, height: ListHeight) -> Self {
        self.height = height;
        self
    }

    /// The list's accessible name ("Export queue").
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn row_height(mut self, height: RowHeight) -> Self {
        self.row_height = Some(height);
        self
    }

    /// The list-level right-click menu, built when it opens. A right-click anywhere in the list opens it, on the empty
    /// area below the rows and on an empty list included; a row that has a menu of its own keeps it. No entries, no menu.
    pub fn context_menu(mut self, entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Self {
        self.menu = Some(Rc::new(move |window, cx| Rc::new(entries(window, cx))));
        self
    }

    /// What the list says when it has no rows: one plain sentence, centred.
    pub fn empty(mut self, message: impl Into<SharedString>) -> Self {
        self.empty = Some(message.into());
        self
    }
}

impl RenderOnce for VirtualList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let mut frame = div().w_full().flex().flex_col().overflow_hidden();
        frame = match self.height.px() {
            Some(h) => frame.h(px(h)),
            None => frame.size_full(),
        };
        if self.count == 0 {
            let (size, line, _, face) = Text::Body.metrics();
            let frame = frame
                .items_center()
                .justify_center()
                .text_size(size)
                .line_height(line)
                .font_family(face.family())
                .text_color(p.subtle.hsla())
                .children(self.empty);
            return match self.menu {
                Some(menu) => area_menu(frame.id((self.id, "frame")), menu).into_any_element(),
                None => frame.into_any_element(),
            };
        }
        let rows = self.rows.clone();
        let row_height = self.row_height.map(|h| match h {
            RowHeight::Single => px(32.),
            RowHeight::Double => px(44.),
        });
        let list = frame
            .id((self.id.clone(), "frame"))
            .child(with_scrollbar(
                uniform_list(self.id, self.count, move |range, window, cx| {
                    // Every row spans the list, so columns inside rows line up.
                    rows(range, window, cx)
                        .into_iter()
                        .map(|row| {
                            let cell = div().w_full();
                            match row_height {
                                Some(h) => cell.h(h).child(row).into_any_element(),
                                None => cell.child(row).into_any_element(),
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .size_full()
                .track_scroll(&self.scroll),
                &self.scroll,
            ));
        let list = match self.menu {
            Some(menu) => area_menu(list, menu).into_any_element(),
            None => list.into_any_element(),
        };
        // A label makes the list a named list for accessibility and Chase ("Export queue").
        match self.label {
            Some(label) => div()
                .id(SharedString::from(format!("{label}-list")))
                .role(Role::List)
                .aria_label(label)
                .test_support()
                .size_full()
                .child(list)
                .into_any_element(),
            None => list,
        }
    }
}

pub fn stories() -> crate::story::Stories {
    use crate::primitives::{panel, text, vstack};
    use crate::story::Story;
    use crate::theme::{Fg, Surface};
    use crate::tokens::Space;

    vec![
        Story {
            name: "list/virtual-10k",
            render: |window, cx| {
                let scroll =
                    window.use_keyed_state("virtual-10k", cx, |_, _| UniformListScrollHandle::new()).read(cx).clone();
                panel(Surface::Card)
                    .fill()
                    .child(VirtualList::new("rows", 10_000, &scroll, |range, _, _| {
                        range
                            .map(|i| {
                                vstack()
                                    .pad_x(Space::S3)
                                    .pad_y(Space::S1_5)
                                    .child(text(Text::Mono, format!("dvar_{i:05}")))
                                    .child(text(Text::Caption, "A description in the subtle face").fg(Fg::Subtle))
                                    .into_any_element()
                            })
                            .collect()
                    }))
                    .into_any_element()
            },
        },
        Story {
            name: "list/context-menu",
            render: |window, cx| {
                let scroll =
                    window.use_keyed_state("virtual-menu", cx, |_, _| UniformListScrollHandle::new()).read(cx).clone();
                panel(Surface::Card)
                    .fill()
                    .child(
                        VirtualList::new("menu-rows", 3, &scroll, |range, _, _| {
                            range.map(|i| text(Text::Mono, format!("row_{i}")).into_any_element()).collect()
                        })
                        .height(ListHeight::Medium)
                        .context_menu(|_, _| vec![MenuEntry::item("Add property", |_, _| {}), MenuEntry::item("Copy all", |_, _| {})]),
                    )
                    .into_any_element()
            },
        },
        Story {
            name: "list/empty-context-menu",
            render: |window, cx| {
                let scroll =
                    window.use_keyed_state("virtual-empty-menu", cx, |_, _| UniformListScrollHandle::new()).read(cx).clone();
                panel(Surface::Card)
                    .fill()
                    .child(
                        VirtualList::new("empty-menu-rows", 0, &scroll, |_, _, _| Vec::new())
                            .height(ListHeight::Medium)
                            .empty("No properties. Right-click to add one.")
                            .context_menu(|_, _| vec![MenuEntry::item("Add property", |_, _| {})]),
                    )
                    .into_any_element()
            },
        },
        Story {
            name: "list/empty",
            render: |window, cx| {
                let scroll =
                    window.use_keyed_state("virtual-empty", cx, |_, _| UniformListScrollHandle::new()).read(cx).clone();
                panel(Surface::Card)
                    .fill()
                    .child(
                        VirtualList::new("rows", 0, &scroll, |_, _, _| Vec::new())
                            .height(ListHeight::Medium)
                            .empty("No dvars set. Search above to add one."),
                    )
                    .into_any_element()
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Pixels, point};

    use crate::menu_view::fallback_may_open;

    #[test]
    fn a_list_menu_opens_unless_a_row_menu_claimed_the_press() {
        let at = point(Pixels::from(10.), Pixels::from(20.));
        assert!(fallback_may_open(at), "nothing claimed the press, so the list menu opens");
        crate::menu_view::claim_for_test(at);
        assert!(!fallback_may_open(at), "a row menu took this press, so the list menu stands down");
        assert!(fallback_may_open(point(Pixels::from(11.), Pixels::from(20.))), "a later press elsewhere is free");
    }
}
