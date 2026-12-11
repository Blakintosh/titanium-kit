//! L3 `PickList`: a search box over a short list that picks one row. The search narrows it (the app answers each
//! [`PickListEvent::Query`] with new items), ↑↓ move the highlight while the keyboard stays in the box, a click picks
//! a row, and Enter is left to the dialog around it. Apex's New asset uses it for the GDT (hundreds of files, so a
//! search over a short list, not a drop-down of paths).

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, Role,
    ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt, UniformListScrollHandle, Window, div,
    px, uniform_list,
};

use crate::field::{SearchField, TextInput, TextInputEvent, text_input};
use crate::theme::Theme;
use crate::tokens::Text;

/// One row: a data-face title, a faint folder after it, and a faint detail at the end.
#[derive(Clone, Debug, Default)]
pub struct PickItem {
    pub title: SharedString,
    pub folder: SharedString,
    pub detail: SharedString,
    /// Shown as a tooltip-sized hint in the accessible label ("last used").
    pub label: SharedString,
}

/// What a [`PickList`] tells the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickListEvent {
    /// The text in the box changed: answer with [`PickList::set_items`].
    Query(String),
    /// The user moved the highlight (a key or a click) to this row.
    Picked(usize),
}

pub struct PickList {
    label: SharedString,
    input: Entity<TextInput>,
    items: Vec<PickItem>,
    selected: Option<usize>,
    empty: SharedString,
    scroll: UniformListScrollHandle,
    _sub: Subscription,
}

impl EventEmitter<PickListEvent> for PickList {}

/// How tall the list is: five rows of 28 px, with room for the next row's edge to show it scrolls.
const LIST_HEIGHT: f32 = 148.0;
const ROW_HEIGHT: f32 = 28.0;

impl PickList {
    pub fn new(label: impl Into<SharedString>, placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| text_input(placeholder, window, cx));
        let sub = cx.subscribe(&input, |_: &mut Self, input, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Change) {
                let text = input.read(cx).value().to_string();
                cx.emit(PickListEvent::Query(text));
            }
        });
        PickList {
            label: label.into(),
            input,
            items: Vec::new(),
            selected: None,
            empty: "Nothing matches".into(),
            scroll: UniformListScrollHandle::new(),
            _sub: sub,
        }
    }

    /// What the list says when it has no rows.
    pub fn set_empty_text(&mut self, text: impl Into<SharedString>) {
        self.empty = text.into();
    }

    /// Replaces the rows; `selected` is the highlighted one. Setting it never emits [`PickListEvent::Picked`].
    pub fn set_items(&mut self, items: Vec<PickItem>, selected: Option<usize>, cx: &mut Context<Self>) {
        self.items = items;
        self.selected = selected.filter(|i| *i < self.items.len());
        if let Some(i) = self.selected {
            self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The search box, to focus it or read its text.
    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.items.is_empty() {
            return;
        }
        let last = self.items.len() - 1;
        let to = match (self.selected, down) {
            (None, _) => 0,
            (Some(i), true) => (i + 1).min(last),
            (Some(i), false) => i.saturating_sub(1),
        };
        self.pick(to, cx);
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected != Some(index) {
            self.selected = Some(index);
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            cx.emit(PickListEvent::Picked(index));
            cx.notify();
        }
    }
}

impl Render for PickList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let entity = cx.entity();
        let keys = entity.clone();
        let (size, line, _, face) = Text::Body.metrics();
        let mono = Text::Mono.family();
        let items = self.items.clone();
        let selected = self.selected;
        let rows: AnyElement = if items.is_empty() {
            div()
                .h(px(LIST_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.subtle.hsla())
                .child(self.empty.clone())
                .into_any_element()
        } else {
            let click = entity.clone();
            let list = uniform_list("pick-rows", items.len(), move |range, _, cx| {
                let p = Theme::get(cx).palette;
                range
                    .map(|i| {
                        let item = &items[i];
                        let target = click.clone();
                        let is_selected = selected == Some(i);
                        let mut row = div()
                            .id(("pick-item", i))
                            .role(Role::ListItem)
                            .aria_label(if item.label.is_empty() { item.title.clone() } else { item.label.clone() })
                            .aria_selected(is_selected)
                            .test_support()
                            .w_full()
                            .h(px(ROW_HEIGHT))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .rounded(crate::props::popup::row_radius())
                            .cursor_pointer()
                            .child(div().flex_none().font_family(mono).text_size(px(crate::tokens::Text::Mono.size_px())).child(item.title.clone()))
                            .child(
                                div().flex_1().min_w_0().truncate().text_size(px(crate::tokens::Text::Caption.size_px())).text_color(p.subtle.hsla()).child(item.folder.clone()),
                            )
                            .child(div().flex_none().text_size(px(crate::tokens::Text::Caption.size_px())).text_color(p.subtle.hsla()).child(item.detail.clone()))
                            .on_click(move |_, _, cx| target.update(cx, |this, cx| this.pick(i, cx)));
                        // An inset fill, as a menu line's highlight is.
                        row = if is_selected {
                            row.bg(p.accent.with_alpha(0.15).hsla())
                        } else {
                            let hover = p.hover.hsla();
                            row.hover(move |s| s.bg(hover))
                        };
                        row.into_any_element()
                    })
                    .collect::<Vec<AnyElement>>()
            })
            .size_full()
            .track_scroll(&self.scroll);
            div().h(px(LIST_HEIGHT)).child(crate::list::with_scrollbar(list, &self.scroll)).into_any_element()
        };
        div()
            .id("pick-list")
            .role(Role::List)
            .aria_label(self.label.clone())
            .test_support()
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .capture_key_down(move |event: &KeyDownEvent, _, cx| {
                let k = &event.keystroke;
                if k.modifiers.modified() {
                    return;
                }
                let key = k.key.as_str();
                if key == "down" || key == "up" {
                    keys.update(cx, |this, cx| this.step(key == "down", cx));
                    cx.stop_propagation();
                }
            })
            .child(SearchField::new(&self.input))
            .child(rows)
    }
}

pub fn stories() -> crate::story::Stories {
    use crate::primitives::panel;
    use crate::story::Story;
    use crate::theme::Surface;
    use crate::tokens::Space;

    vec![
        Story {
            name: "picklist/gdts",
            render: |window, cx| {
                let list = window
                    .use_keyed_state("picklist-gdts", cx, |window, cx| {
                        let mut list = PickList::new("GDT", "Search GDTs", window, cx);
                        let items = ["zm_weapons", "zm_castle", "zm_tomb", "mp_weapons", "t7_camos", "t7_fx"]
                            .iter()
                            .map(|n| PickItem {
                                title: (*n).into(),
                                folder: "source_data".into(),
                                detail: "128 assets".into(),
                                label: SharedString::default(),
                            })
                            .collect();
                        list.set_items(items, Some(1), cx);
                        list
                    });
                panel(Surface::Card).pad(Space::S4).child(list).into_any_element()
            },
        },
        Story {
            name: "picklist/no-match",
            render: |window, cx| {
                let list = window
                    .use_keyed_state("picklist-empty", cx, |window, cx| {
                        let mut list = PickList::new("GDT", "Search GDTs", window, cx);
                        list.set_empty_text("No GDT is named like “zzz”.");
                        list
                    });
                panel(Surface::Card).pad(Space::S4).child(list).into_any_element()
            },
        },
    ]
}
