//! `LineListEditor`: a list of single-line values (materials, tags, lines), or of pairs.

use gpui_kit::component::input::{Delete, Enter, Escape, Input, MoveDown, MoveUp};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EntityId, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};

use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::Theme;
use crate::tokens::{Radius, Text};

/// One item: a line, or a pair (`second` is the pair's second column).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineItem {
    pub text: SharedString,
    pub second: Option<SharedString>,
}

impl LineItem {
    pub fn line(text: impl Into<SharedString>) -> Self {
        LineItem { text: text.into(), second: None }
    }

    pub fn pair(first: impl Into<SharedString>, second: impl Into<SharedString>) -> Self {
        LineItem { text: first.into(), second: Some(second.into()) }
    }
}

/// The list changed: an item was edited, added or removed. Each is one edit; the whole list comes with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineListEvent {
    Change(Vec<LineItem>),
}

struct Row {
    fields: Vec<Entity<TextInput>>,
    item: LineItem,
}

/// One row's height.
const ROW: f32 = 26.;
/// Room kept clear of the scroll bar while the list scrolls, so it never covers ✕.
const SCROLLBAR_ROOM: f32 = 14.;

/// A list of single-line values with an Add field at the end, optionally as pairs in two titled columns.
///
/// Keys: Enter commits and moves to the next item (in a pair, from the first column to the second; after the last
/// item, to the Add field, which keeps the keyboard after adding); ↑/↓ commit and move between items, keeping the
/// column, and leave the list at either end; Delete in an empty item removes it; Esc puts back what an item held.
/// ✕ removes an item: it acts on press, isn't a tab stop, and shows on the hovered or focused item. An item emptied
/// by an edit is removed. The list grows to its row limit, then scrolls.
///
/// # Use when
/// A property whose value is a list of names (materials, hide tags) or of pairs (skin overrides).
/// # Don't use when
/// Rows have several typed columns: use `RecordTable`.
/// # Example
/// ```ignore
/// let tags = cx.new(|cx| LineListEditor::lines("Hide tags", "Add a tag", items, window, cx));
/// ```
pub struct LineListEditor {
    label: SharedString,
    titles: Option<[SharedString; 2]>,
    placeholders: Vec<SharedString>,
    rows: Vec<Row>,
    add: Vec<Entity<TextInput>>,
    max_rows: usize,
    scroll: ScrollHandle,
    subscriptions: Vec<(EntityId, Subscription)>,
}

impl EventEmitter<LineListEvent> for LineListEditor {}

impl Focusable for LineListEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let first = self.rows.first().map(|r| &r.fields[0]).unwrap_or(&self.add[0]);
        first.read(cx).focus_handle(cx)
    }
}

/// Where a field is: an item's row (`rows.len()` is the Add row) and its column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    row: usize,
    column: usize,
}

impl LineListEditor {
    /// A list of single lines; `placeholder` is the Add field's ("Add a tag").
    pub fn lines(
        label: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        items: Vec<LineItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(label.into(), None, vec![placeholder.into()], items, window, cx)
    }

    /// A list of pairs in two columns: `titles` head the columns ("Surface material", "Override") and
    /// `placeholders` are the Add fields' ("Surface material", "Replacement"). A pair is added once both are filled.
    pub fn pairs(
        label: impl Into<SharedString>,
        titles: [SharedString; 2],
        placeholders: [SharedString; 2],
        items: Vec<LineItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(label.into(), Some(titles), placeholders.to_vec(), items, window, cx)
    }

    fn build(
        label: SharedString,
        titles: Option<[SharedString; 2]>,
        placeholders: Vec<SharedString>,
        items: Vec<LineItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = LineListEditor {
            label,
            titles,
            placeholders,
            rows: Vec::new(),
            add: Vec::new(),
            max_rows: 8,
            scroll: ScrollHandle::new(),
            subscriptions: Vec::new(),
        };
        this.add = (0..this.columns()).map(|c| this.new_field(SharedString::default(), Some(c), window, cx)).collect();
        this.set_items(items, window, cx);
        this
    }

    /// How many rows show before the list scrolls (8 by default).
    pub fn set_max_rows(&mut self, rows: usize, cx: &mut Context<Self>) {
        self.max_rows = rows.max(1);
        cx.notify();
    }

    /// The items as the record holds them. An item being typed in keeps its typing.
    pub fn set_items(&mut self, items: Vec<LineItem>, window: &mut Window, cx: &mut Context<Self>) {
        for (i, item) in items.iter().enumerate() {
            if let Some(row) = self.rows.get_mut(i) {
                if row.item != *item {
                    row.item = item.clone();
                    let texts = Self::texts(item);
                    for (field, text) in row.fields.iter().zip(texts) {
                        field.update(cx, |f, cx| f.set_value(text, window, cx));
                    }
                }
            } else {
                let fields: Vec<_> =
                    Self::texts(item).into_iter().take(self.columns()).map(|t| self.new_field(t, None, window, cx)).collect();
                self.rows.push(Row { fields, item: item.clone() });
            }
        }
        for row in self.rows.drain(items.len()..) {
            for field in row.fields {
                self.subscriptions.retain(|(id, _)| *id != field.entity_id());
            }
        }
        cx.notify();
    }

    /// The keyboard is in one of the list's fields.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.rows.iter().flat_map(|r| &r.fields).chain(&self.add).any(|f| f.read(cx).focus_handle(cx).is_focused(window))
    }

    pub fn items(&self) -> Vec<LineItem> {
        self.rows.iter().map(|r| r.item.clone()).collect()
    }

    fn columns(&self) -> usize {
        if self.titles.is_some() { 2 } else { 1 }
    }

    fn texts(item: &LineItem) -> Vec<SharedString> {
        vec![item.text.clone(), item.second.clone().unwrap_or_default()]
    }

    /// A text field for an item (or, with `add_column`, the Add field's column).
    fn new_field(&mut self, text: SharedString, add_column: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextInput> {
        let placeholder = add_column.and_then(|c| self.placeholders.get(c).cloned()).unwrap_or_default();
        let field = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder(placeholder);
            input.set_value(text, window, cx);
            input
        });
        let id = field.entity_id();
        let subscription = cx.subscribe_in(&field, window, move |this: &mut Self, _, event: &TextInputEvent, window, cx| {
            if matches!(event, TextInputEvent::Blur) {
                this.blurred(id, window, cx);
            }
        });
        self.subscriptions.push((id, subscription));
        field
    }

    fn place_of(&self, id: EntityId) -> Option<Place> {
        if let Some(column) = self.add.iter().position(|f| f.entity_id() == id) {
            return Some(Place { row: self.rows.len(), column });
        }
        self.rows.iter().enumerate().find_map(|(row, r)| r.fields.iter().position(|f| f.entity_id() == id).map(|column| Place { row, column }))
    }

    fn field_at(&self, place: Place) -> Option<&Entity<TextInput>> {
        if place.row == self.rows.len() { self.add.get(place.column) } else { self.rows.get(place.row)?.fields.get(place.column) }
    }

    fn focus_at(&self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let place = Place { row: place.row.min(self.rows.len()), column: place.column.min(self.columns() - 1) };
        if let Some(field) = self.field_at(place) {
            let field = field.clone();
            field.update(cx, |f, cx| f.focus(window, cx));
            self.scroll.scroll_to_item(place.row);
        }
    }

    fn blurred(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        match self.place_of(id) {
            Some(place) if place.row < self.rows.len() => {
                self.commit_row(place.row, window, cx);
            }
            Some(_) => {
                // Leaving the Add field adds what it holds once it's complete (a pair needs both halves).
                let leaving_to_partner = self.add.iter().any(|f| f.read(cx).focus_handle(cx).is_focused(window));
                if !leaving_to_partner {
                    self.commit_add(window, cx);
                }
            }
            None => {}
        }
    }

    /// Commits row `row`'s typing. Returns whether the row is still there (an emptied item is removed).
    fn commit_row(&mut self, row: usize, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.rows.get(row) else { return false };
        let texts: Vec<SharedString> = r.fields.iter().map(|f| SharedString::from(f.read(cx).value().trim().to_string())).collect();
        if texts.iter().all(|t| t.is_empty()) {
            self.remove(row, cx);
            return false;
        }
        let item = LineItem { text: texts[0].clone(), second: texts.get(1).cloned() };
        if item != r.item {
            self.rows[row].item = item;
            cx.emit(LineListEvent::Change(self.items()));
        }
        true
    }

    /// Appends the Add field's text as an item (trimmed) and empties it. Returns whether it added.
    fn commit_add(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let texts: Vec<SharedString> = self.add.iter().map(|f| SharedString::from(f.read(cx).value().trim().to_string())).collect();
        if texts.iter().any(|t| t.is_empty()) {
            return false;
        }
        let item = LineItem { text: texts[0].clone(), second: texts.get(1).cloned() };
        let fields: Vec<_> = Self::texts(&item).into_iter().take(self.columns()).map(|t| self.new_field(t, None, window, cx)).collect();
        self.rows.push(Row { fields, item });
        for field in self.add.clone() {
            field.update(cx, |f, cx| f.set_value("", window, cx));
        }
        cx.emit(LineListEvent::Change(self.items()));
        cx.notify();
        true
    }

    fn remove(&mut self, row: usize, cx: &mut Context<Self>) {
        if row >= self.rows.len() {
            return;
        }
        let removed = self.rows.remove(row);
        for field in removed.fields {
            self.subscriptions.retain(|(id, _)| *id != field.entity_id());
        }
        cx.emit(LineListEvent::Change(self.items()));
        cx.notify();
    }

    fn enter(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let pair = self.columns() == 2;
        if place.row == self.rows.len() {
            if pair && place.column == 0 {
                self.focus_at(Place { row: place.row, column: 1 }, window, cx);
            } else if self.commit_add(window, cx) {
                self.focus_at(Place { row: self.rows.len(), column: 0 }, window, cx);
            }
            return;
        }
        if pair && place.column == 0 {
            self.focus_at(Place { row: place.row, column: 1 }, window, cx);
            return;
        }
        let stays = self.commit_row(place.row, window, cx);
        // An emptied item is gone, so its index is the next one's.
        let next = if stays { place.row + 1 } else { place.row };
        self.focus_at(Place { row: next, column: 0 }, window, cx);
    }

    /// ↑/↓: commit and move, keeping the column. Returns false at either end, where the keys belong to the form.
    fn walk(&mut self, place: Place, down: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let last = self.rows.len();
        if (down && place.row >= last) || (!down && place.row == 0) {
            return false;
        }
        let mut target = if down { place.row + 1 } else { place.row - 1 };
        if place.row < last && !self.commit_row(place.row, window, cx) && down {
            target -= 1;
        }
        self.focus_at(Place { row: target, column: place.column }, window, cx);
        true
    }

    fn escape(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let committed = if place.row == self.rows.len() {
            SharedString::default()
        } else {
            Self::texts(&self.rows[place.row].item)[place.column].clone()
        };
        let Some(field) = self.field_at(place).cloned() else { return false };
        if field.read(cx).value() == committed {
            return false;
        }
        field.update(cx, |f, cx| f.set_value(committed, window, cx));
        true
    }

    fn render_field(&self, field: &Entity<TextInput>, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let id = field.entity_id();
        let input = super::mono_input(Input::new(field).aria_label(name), px(ROW - 2.));
        div()
            .id(("field", id.as_u64()))
            .flex_1()
            .min_w_0()
            .on_action(cx.listener(move |this, _: &Enter, window, cx| {
                if let Some(place) = this.place_of(id) {
                    this.enter(place, window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &Escape, window, cx| {
                if !this.place_of(id).is_some_and(|place| this.escape(place, window, cx)) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(move |this, _: &MoveUp, window, cx| {
                if !this.place_of(id).is_some_and(|place| this.walk(place, false, window, cx)) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(move |this, _: &MoveDown, window, cx| {
                if !this.place_of(id).is_some_and(|place| this.walk(place, true, window, cx)) {
                    cx.propagate();
                }
            }))
            // Before the field sees it: Delete in an empty item removes the item.
            .capture_action(cx.listener(move |this, _: &Delete, window, cx| {
                let Some(place) = this.place_of(id) else { return };
                let empty = this.field_at(place).is_some_and(|f| f.read(cx).value().is_empty());
                if place.row < this.rows.len() && empty {
                    cx.stop_propagation();
                    this.remove(place.row, cx);
                    this.focus_at(Place { row: place.row, column: 0 }, window, cx);
                }
            }))
            .child(input)
            .into_any_element()
    }

    /// One item: its field(s) and ✕.
    fn render_line(&self, i: usize, room: gpui_kit::Pixels, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = Theme::get(cx).palette;
        let row = &self.rows[i];
        let focused = row.fields.iter().any(|f| f.read(cx).focus_handle(cx).is_focused(window));
        let shown = if row.item.text.is_empty() { row.item.second.clone().unwrap_or_default() } else { row.item.text.clone() };
        let fields: Vec<AnyElement> = row
            .fields
            .iter()
            .enumerate()
            .map(|(c, f)| {
                let name = match &self.titles {
                    Some(titles) => format!("{} {}: {}", self.label, i + 1, titles[c]),
                    None => format!("{} {}", self.label, i + 1),
                };
                self.render_field(f, name.into(), cx)
            })
            .collect();
        let group = SharedString::from(format!("line-{i}"));
        let remove = div()
            .id(("remove", i))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Remove {shown}")))
            .test_support()
            .flex_none()
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(Radius::Xs.px())
            .cursor_pointer()
            .text_color(p.muted.hsla())
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .hover(move |s| s.bg(p.hover.hsla()).text_color(p.danger.hsla()))
            .tooltip(super::tip("Remove"))
            .child(Icon::Close.xsmall())
            // Acts on press and never takes the keyboard, so the item's field keeps it.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.remove(i, cx);
                }),
            );
        let remove = if focused { remove.visible() } else { remove };
        div()
            .id(("line", i))
            .group(group)
            .role(Role::ListItem)
            .aria_label(shown)
            .test_support()
            .h(px(ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .pr(room)
            .children(fields)
            .child(remove)
            .into_any_element()
    }
}

impl Render for LineListEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (caption, caption_line, _, ui) = Text::Caption.metrics();
        let count = self.rows.len() + 1;
        let scrolls = count > self.max_rows;
        let room = if scrolls { px(SCROLLBAR_ROOM) } else { px(0.) };

        let mut lines: Vec<AnyElement> = Vec::with_capacity(count);
        for i in 0..self.rows.len() {
            lines.push(self.render_line(i, room, window, cx));
        }
        let add_fields: Vec<AnyElement> =
            self.add.iter().enumerate().map(|(c, f)| self.render_field(f, self.placeholders[c].clone(), cx)).collect();
        lines.push(
            div()
                .id("add")
                .h(px(ROW))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .pr(room)
                .children(add_fields)
                // The Add row keeps ✕'s column so the fields line up.
                .child(div().flex_none().w(px(20.)))
                .into_any_element(),
        );

        let header = self.titles.clone().map(|[a, b]| {
            div()
                .flex()
                .gap(px(4.))
                .pr(room)
                .text_size(caption)
                .line_height(caption_line)
                .font_family(ui.family())
                .text_color(p.subtle.hsla())
                .child(div().flex_1().child(a))
                .child(div().flex_1().child(b))
                .child(div().flex_none().w(px(20.)))
        });
        let body = div().id("lines").flex().flex_col().gap(px(0.)).overflow_y_scroll().track_scroll(&self.scroll).children(lines);
        let body = if scrolls {
            div()
                .relative()
                .h(px(ROW * self.max_rows as f32))
                .child(body.size_full())
                .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always))
                .into_any_element()
        } else {
            body.into_any_element()
        };
        div()
            .id("line-list")
            .role(Role::List)
            .aria_label(self.label.clone())
            .test_support()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(header)
            .child(body)
    }
}
