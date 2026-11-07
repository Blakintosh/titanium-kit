//! L3 `OverflowToolbar`: a row of tool buttons that hides the ones that do not fit behind a `»` button (Qt's toolbar
//! extension, which Radiant's toolbars have).
//!
//! The app hands over each button together with the menu line that stands for it (its label, icon, check state and
//! disabled reason, from the same command). The row measures every button as it is drawn, keeps the widths, and draws
//! only the leading buttons that fit beside the `»` button; the rest are the lines of the menu that button opens. The
//! `»` button is a tab stop (Enter or Space opens the menu, the arrow keys walk it), as any tool button is.
//!
//! A button not measured yet (the first frame, a button just added) makes the row draw every button, clipped, for one
//! frame, so the widths exist before it decides.

use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _, Window, div, px,
};

use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::menu_view::Dropdown;
use crate::theme::Theme;
use crate::titlebar_parts::ToolButton;

/// The gap after each button, as [`crate::shell::Toolbar`] spaces its buttons.
const GAP: f32 = 2.0;
/// The `»` button: a 28 px tool button and the gap after it.
const CHEVRON: f32 = 28.0 + GAP;
/// The row's side padding.
const PAD: f32 = 8.0;
const HEIGHT: f32 = 38.0;

enum Slot {
    Item { element: AnyElement, entry: MenuEntry },
    Separator,
}

/// A toolbar row that folds the buttons that do not fit into a `»` menu.
///
/// # Use when
/// A toolbar can be narrower than its buttons (a view window's toolbars in a narrow pane).
/// # Don't use when
/// The row can wrap or scroll instead, or it holds a handful of fixed buttons in a window with a minimum width.
/// # Example
/// ```ignore
/// OverflowToolbar::new("grid-toolbar")
///     .item(ToolButton::new("save", "Save").icon(Icon::Save), MenuEntry::item("Save", save).icon(Icon::Save))
///     .separator()
///     .item(ToolButton::new("lock", "Lock").icon(Icon::Lock).checked(on), MenuEntry::item("Lock", lock).icon(Icon::Lock).checked(on))
/// ```
#[derive(IntoElement)]
pub struct OverflowToolbar {
    id: SharedString,
    label: SharedString,
    slots: Vec<Slot>,
}

impl OverflowToolbar {
    pub fn new(id: impl Into<SharedString>) -> Self {
        OverflowToolbar { id: id.into(), label: SharedString::from("Toolbar"), slots: Vec::new() }
    }
    /// The name assistive technology reads for the row.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }
    /// A button, and the menu line that stands for it when it is folded away.
    pub fn item(mut self, element: impl IntoElement, entry: MenuEntry) -> Self {
        self.slots.push(Slot::Item { element: element.into_any_element(), entry });
        self
    }
    /// A divider between groups; a folded one becomes a separator line.
    pub fn separator(mut self) -> Self {
        self.slots.push(Slot::Separator);
        self
    }
}

#[derive(Default)]
struct RowState {
    /// Each slot's width with its gap, 0 until drawn.
    widths: Vec<f32>,
    /// The room for buttons: the row's width less its padding, 0 until painted.
    room: f32,
}

/// How many leading slots are drawn. All of them when they fit or are not all measured; else the ones that fit beside
/// the `»` button, with no separator left dangling at the end.
pub(crate) fn fit(widths: &[f32], separators: &[bool], room: f32) -> usize {
    let n = widths.len();
    if room <= 0.0 || widths.iter().any(|w| *w <= 0.0) || widths.iter().sum::<f32>() <= room {
        return n;
    }
    let mut used = 0.0;
    let mut shown = 0;
    for w in widths {
        if used + w > room - CHEVRON {
            break;
        }
        used += w;
        shown += 1;
    }
    while shown > 0 && separators[shown - 1] {
        shown -= 1;
    }
    shown
}

/// The folded slots as a menu: no separator first, last or twice in a row.
pub(crate) fn folded_menu(entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    let mut out: Vec<MenuEntry> = Vec::with_capacity(entries.len());
    for entry in entries {
        if matches!(entry, MenuEntry::Separator) && matches!(out.last(), None | Some(MenuEntry::Separator)) {
            continue;
        }
        out.push(entry);
    }
    while matches!(out.last(), Some(MenuEntry::Separator)) {
        out.pop();
    }
    out
}

impl RenderOnce for OverflowToolbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let state: Entity<RowState> = window.use_keyed_state(ElementId::from(SharedString::from(format!("{}-overflow", self.id))), cx, |_, _| RowState::default());
        let count = self.slots.len();
        let separators: Vec<bool> = self.slots.iter().map(|s| matches!(s, Slot::Separator)).collect();
        let (widths, room) = {
            let s = state.read(cx);
            let mut widths = s.widths.clone();
            widths.resize(count, 0.0);
            (widths, s.room)
        };
        let shown = fit(&widths, &separators, room);

        let mut drawn: Vec<AnyElement> = Vec::with_capacity(shown);
        let mut folded: Vec<MenuEntry> = Vec::new();
        for (i, slot) in self.slots.into_iter().enumerate() {
            if i >= shown {
                folded.push(match slot {
                    Slot::Item { entry, .. } => entry,
                    Slot::Separator => MenuEntry::Separator,
                });
                continue;
            }
            let content = match slot {
                Slot::Item { element, .. } => element,
                Slot::Separator => div().w(px(1.)).h(px(18.)).mx(px(6.)).bg(p.border_strong.hsla()).into_any_element(),
            };
            let state = state.clone();
            let cell = div().flex().flex_none().items_center().pr(px(GAP));
            #[cfg(test)]
            let cell = cell.debug_selector(|| format!("overflow-item-{i}"));
            drawn.push(
                cell
                    .on_prepaint(move |bounds, _, cx| {
                        let now = f32::from(bounds.size.width);
                        state.update(cx, |s, cx| {
                            if s.widths.len() <= i {
                                s.widths.resize(i + 1, 0.0);
                            }
                            if (s.widths[i] - now).abs() > 0.5 {
                                s.widths[i] = now;
                                cx.notify();
                            }
                        });
                    })
                    .child(content)
                    .into_any_element(),
            );
        }

        let folded = folded_menu(folded);
        let more = (!folded.is_empty()).then(|| {
            let id = ElementId::from(SharedString::from(format!("{}-more", self.id)));
            let hidden = folded.iter().filter(|e| matches!(e, MenuEntry::Item { .. } | MenuEntry::Submenu { .. })).count();
            let button = ToolButton::new(id.clone(), "More tools").icon(Icon::ChevronsRight).tooltip(format!("{hidden} more"));
            let cell = div().flex_none().occlude();
            #[cfg(test)]
            let cell = cell.debug_selector(|| "overflow-more".to_owned());
            cell.child(Dropdown::new(id, Rc::new(folded), move |toggle| button.on_click(move |window, cx| toggle(window, cx)).into_any_element()))
        });

        let row_state = state;
        div()
            .id(ElementId::from(self.id))
            .role(Role::Toolbar)
            .aria_label(self.label)
            .test_support()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .h(px(HEIGHT))
            .px(px(PAD))
            .on_prepaint(move |bounds, _, cx| {
                let room = (f32::from(bounds.size.width) - 2.0 * PAD).max(0.0);
                row_state.update(cx, |s, cx| {
                    if (s.room - room).abs() > 0.5 {
                        s.room = room;
                        cx.notify();
                    }
                });
            })
            .child(div().flex().flex_1().min_w_0().items_center().overflow_hidden().children(drawn))
            .children(more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_drawn_when_it_fits_or_is_not_measured_yet() {
        let sep = [false, false, false];
        assert_eq!(fit(&[30., 30., 30.], &sep, 90.), 3);
        assert_eq!(fit(&[30., 0., 30.], &sep, 40.), 3, "an unmeasured button is drawn so it can be measured");
        assert_eq!(fit(&[30., 30., 30.], &sep, 0.), 3, "no width painted yet");
    }

    #[test]
    fn the_buttons_that_do_not_fit_beside_the_chevron_are_folded() {
        let sep = [false; 4];
        // 4 x 30 = 120 > 100; the chevron takes 30, leaving 70: two buttons.
        assert_eq!(fit(&[30., 30., 30., 30.], &sep, 100.), 2);
        assert_eq!(fit(&[30., 30., 30., 30.], &sep, 20.), 0);
    }

    #[test]
    fn a_separator_is_never_left_hanging_before_the_chevron() {
        let sep = [false, true, false, false];
        assert_eq!(fit(&[30., 13., 30., 30.], &sep, 80.), 1);
    }

    #[test]
    fn the_folded_menu_has_no_separator_first_last_or_doubled() {
        let item = |l: &str| MenuEntry::item(l.to_owned(), |_, _| {});
        let menu = folded_menu(vec![MenuEntry::Separator, item("a"), MenuEntry::Separator, MenuEntry::Separator, item("b"), MenuEntry::Separator]);
        let shape: Vec<&str> = menu
            .iter()
            .map(|e| match e {
                MenuEntry::Separator => "-",
                MenuEntry::Item { label, .. } => label.as_ref(),
                _ => "?",
            })
            .collect();
        assert_eq!(shape, ["a", "-", "b"]);
    }

    struct Host(f32);

    impl gpui_kit::Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            bar(self.0)
        }
    }

    fn bar(width: f32) -> impl IntoElement {
        let mut bar = OverflowToolbar::new("t");
        for i in 0..6 {
            bar = bar.item(ToolButton::new(SharedString::from(format!("b{i}")), format!("B{i}")).icon(Icon::Save), MenuEntry::item(format!("B{i}"), |_, _| {}).icon(Icon::Save));
        }
        div().w(px(width)).child(bar)
    }

    /// Draws `width` wide until the row's measured widths settle, and says which buttons and whether the `»` button are drawn.
    fn drawn_at(cx: &mut gpui_kit::TestAppContext, width: f32) -> (Vec<usize>, bool) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let (view, cx) = cx.add_window_view(|_, _| Host(width));
        for _ in 0..4 {
            let view = view.clone();
            cx.draw(gpui_kit::point(px(0.), px(0.)), gpui_kit::size(px(600.), px(60.)), move |_, _| view.into_any_element());
        }
        const NAMES: [&str; 6] = ["overflow-item-0", "overflow-item-1", "overflow-item-2", "overflow-item-3", "overflow-item-4", "overflow-item-5"];
        let shown = (0..6).filter(|i| cx.debug_bounds(NAMES[*i]).is_some()).collect();
        (shown, cx.debug_bounds("overflow-more").is_some())
    }

    #[gpui_kit::test]
    fn a_wide_row_draws_every_button_and_no_chevron(cx: &mut gpui_kit::TestAppContext) {
        assert_eq!(drawn_at(cx, 400.), ((0..6).collect(), false));
    }

    #[gpui_kit::test]
    fn a_narrow_row_draws_the_buttons_that_fit_and_the_chevron(cx: &mut gpui_kit::TestAppContext) {
        // 150 px less 16 padding is 134: the chevron takes 30, so three 30 px buttons fit.
        assert_eq!(drawn_at(cx, 150.), (vec![0, 1, 2], true));
    }
}
