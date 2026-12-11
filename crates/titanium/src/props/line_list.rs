//! `LineListEditor`: a list of single-line values (materials, tags, lines), or of pairs.

use std::rc::Rc;

use gpui_kit::base::input::{Delete, Enter, Escape, MoveDown, MoveUp};
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EntityId, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};

use super::reference::{RefEvent, RefField, RefSource};
use super::suggest::{SuggestEvent, SuggestField, SuggestSource};
use crate::textbox::TextBox;
use crate::field::{TextInput, TextInputEvent};
use crate::icon::Icon;
use crate::theme::{Kind, Theme};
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

/// The user asked to open the asset a reference item names (F12, → or Ctrl+click on it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineListOpen(pub SharedString);

/// What the app says about a reference item's name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemCheck {
    /// Shown as a ⚠ beside ▾, with this as its tooltip.
    pub problem: Option<SharedString>,
    /// The name resolves to an asset that can be opened.
    pub can_open: bool,
}

/// What the app says about a name, asked whenever the list changes.
pub type ItemChecker = Rc<dyn Fn(&str, &App) -> ItemCheck>;

/// How one column of items is edited.
#[derive(Clone)]
pub enum ItemEditor {
    /// Plain text.
    Text,
    /// An asset's name, with suggestions from the app's index, the type's dot and a ⚠ for a name that isn't one.
    Reference { kind: Option<Kind>, type_name: SharedString, source: RefSource, check: ItemChecker },
    /// Text with values to pick from (a model's bones or surfaces).
    Suggest { source: Option<SuggestSource>, available: bool },
}

/// A field of an item, of whichever kind its column is edited as.
#[derive(Clone)]
enum Field {
    Text(Entity<TextInput>),
    Ref(Entity<RefField>),
    Suggest(Entity<SuggestField>),
}

impl Field {
    fn id(&self) -> EntityId {
        match self {
            Field::Text(f) => f.entity_id(),
            Field::Ref(f) => f.entity_id(),
            Field::Suggest(f) => f.entity_id(),
        }
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Field::Text(f) => f.read(cx).focus_handle(cx),
            Field::Ref(f) => f.read(cx).focus_handle(cx),
            Field::Suggest(f) => f.read(cx).focus_handle(cx),
        }
    }

    /// What the field shows now, typed or committed.
    fn text(&self, cx: &App) -> SharedString {
        match self {
            Field::Text(f) => f.read(cx).value(),
            Field::Ref(f) => f.read(cx).text(cx),
            Field::Suggest(f) => f.read(cx).text(cx),
        }
    }

    fn set_value(&self, text: SharedString, window: &mut Window, cx: &mut App) {
        match self {
            Field::Text(f) => f.update(cx, |f, cx| f.set_value(text, window, cx)),
            Field::Ref(f) => f.update(cx, |f, cx| f.set_value(text, window, cx)),
            Field::Suggest(f) => f.update(cx, |f, cx| f.set_value(text, window, cx)),
        }
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        match self {
            Field::Text(f) => f.update(cx, |f, cx| f.focus(window, cx)),
            Field::Ref(f) => f.update(cx, |f, cx| f.focus_select(window, cx)),
            Field::Suggest(f) => f.update(cx, |f, cx| f.focus_select(window, cx)),
        }
    }

    fn list_open(&self, cx: &App) -> bool {
        match self {
            Field::Text(_) => false,
            Field::Ref(f) => f.read(cx).is_list_open(),
            Field::Suggest(f) => f.read(cx).is_list_open(),
        }
    }
}

struct Row {
    fields: Vec<Field>,
    item: LineItem,
}

/// One row's height.
const ROW: f32 = 26.;
/// Room kept clear of the scroll bar while the list scrolls, so it never covers ✕.
const SCROLLBAR_ROOM: f32 = 14.;

/// A list of single-line values with an Add field at the end, optionally as pairs in two titled columns.
///
/// Items are plain text by default; [`LineListEditor::set_editors`] makes a column a reference to an asset (with
/// suggestions, the type's dot and a ⚠ for a name that isn't one) or text with values to pick from (a model's bones).
///
/// Keys: Enter commits and moves to the next item (in a pair, from the first column to the second; after the last
/// item, to the Add field, which keeps the keyboard after adding); ↑/↓ commit and move between items, keeping the
/// column, and leave the list at either end; Delete in an empty item removes it; Esc puts back what an item held. An
/// item's own open suggestion list takes ↑/↓/Enter first. ✕ removes an item: it acts on press, isn't a tab stop, and
/// shows on the hovered or focused item. An item emptied by an edit is removed. The list grows to its row limit,
/// then scrolls.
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
    editors: Vec<ItemEditor>,
    rows: Vec<Row>,
    add: Vec<Field>,
    max_rows: usize,
    scroll: ScrollHandle,
    subscriptions: Vec<(EntityId, Subscription)>,
}

impl EventEmitter<LineListEvent> for LineListEditor {}
impl EventEmitter<LineListOpen> for LineListEditor {}

impl Focusable for LineListEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let first = self.rows.first().map(|r| &r.fields[0]).unwrap_or(&self.add[0]);
        first.focus_handle(cx)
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
        let columns = if titles.is_some() { 2 } else { 1 };
        let mut this = LineListEditor {
            label,
            titles,
            placeholders,
            editors: vec![ItemEditor::Text; columns],
            rows: Vec::new(),
            add: Vec::new(),
            max_rows: 8,
            scroll: ScrollHandle::new(),
            subscriptions: Vec::new(),
        };
        this.add = (0..columns).map(|c| this.new_field(SharedString::default(), Some(c), window, cx)).collect();
        this.set_items(items, window, cx);
        this
    }

    /// How each column's items are edited (one entry per column; the rest are plain text). The items and the Add
    /// field are made again with the text they hold.
    pub fn set_editors(&mut self, editors: Vec<ItemEditor>, window: &mut Window, cx: &mut Context<Self>) {
        let columns = self.columns();
        self.editors = (0..columns).map(|c| editors.get(c).cloned().unwrap_or(ItemEditor::Text)).collect();
        self.subscriptions.clear();
        let typed: Vec<SharedString> = self.add.iter().map(|f| f.text(cx)).collect();
        self.add = (0..columns).map(|c| self.new_field(typed[c].clone(), Some(c), window, cx)).collect();
        let items: Vec<LineItem> = self.rows.iter().map(|r| r.item.clone()).collect();
        self.rows.clear();
        self.set_items(items, window, cx);
    }

    /// The values a suggest column offers have moved (the model changed): ask the source again.
    pub fn set_suggest_source(&mut self, column: usize, source: Option<SuggestSource>, available: bool, cx: &mut Context<Self>) {
        let Some(ItemEditor::Suggest { source: held, available: held_available }) = self.editors.get_mut(column) else { return };
        *held = source.clone();
        *held_available = available;
        let fields: Vec<Entity<SuggestField>> = self
            .rows
            .iter()
            .filter_map(|r| r.fields.get(column))
            .chain(self.add.get(column))
            .filter_map(|f| if let Field::Suggest(f) = f { Some(f.clone()) } else { None })
            .collect();
        for field in fields {
            field.update(cx, |f, cx| f.set_source(source.clone(), available, cx));
        }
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
                        field.set_value(text, window, cx);
                    }
                }
            } else {
                let fields: Vec<_> =
                    Self::texts(item).into_iter().take(self.columns()).enumerate().map(|(c, t)| self.new_field_in(t, c, window, cx)).collect();
                self.rows.push(Row { fields, item: item.clone() });
            }
        }
        for row in self.rows.drain(items.len()..) {
            for field in row.fields {
                self.subscriptions.retain(|(id, _)| *id != field.id());
            }
        }
        self.revalidate(cx);
        cx.notify();
    }

    /// Asks the app about every reference item again (the index changed): ⚠ and whether → opens.
    pub fn revalidate(&mut self, cx: &mut Context<Self>) {
        for (c, editor) in self.editors.clone().iter().enumerate() {
            let ItemEditor::Reference { check, .. } = editor else { continue };
            let fields: Vec<(Entity<RefField>, bool)> = self
                .rows
                .iter()
                .filter_map(|r| r.fields.get(c))
                .map(|f| (f, true))
                .chain(self.add.get(c).map(|f| (f, false)))
                .filter_map(|(f, row)| if let Field::Ref(f) = f { Some((f.clone(), row)) } else { None })
                .collect();
            for (field, row) in fields {
                let name = field.read(cx).value().clone();
                let found = if row && !name.trim().is_empty() { check(name.trim(), cx) } else { ItemCheck::default() };
                field.update(cx, |f, cx| {
                    f.set_problem(found.problem, cx);
                    f.set_can_follow(found.can_open, cx);
                });
            }
        }
    }

    /// The keyboard is in one of the list's fields.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.rows.iter().flat_map(|r| &r.fields).chain(&self.add).any(|f| f.focus_handle(cx).is_focused(window))
    }

    /// An item's suggestion list is open.
    pub fn has_open_list(&self, cx: &App) -> bool {
        self.rows.iter().flat_map(|r| &r.fields).chain(&self.add).any(|f| f.list_open(cx))
    }

    #[doc(hidden)]
    pub fn debug_texts(&self, cx: &App) -> Vec<String> {
        self.rows.iter().flat_map(|r| &r.fields).chain(&self.add).map(|f| f.text(cx).to_string()).collect()
    }

    /// The keyboard goes to the first item (the Add field when there are none).
    pub fn focus_first(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_at(Place { row: 0, column: 0 }, window, cx);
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

    fn new_field_in(&mut self, text: SharedString, column: usize, window: &mut Window, cx: &mut Context<Self>) -> Field {
        self.make_field(text, column, false, window, cx)
    }

    /// A field for the Add row's column `column` (with `add_column`), holding `text`.
    fn new_field(&mut self, text: SharedString, add_column: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> Field {
        self.make_field(text, add_column.unwrap_or(0), add_column.is_some(), window, cx)
    }

    fn make_field(&mut self, text: SharedString, column: usize, add: bool, window: &mut Window, cx: &mut Context<Self>) -> Field {
        let placeholder = if add { self.placeholders.get(column).cloned().unwrap_or_default() } else { SharedString::default() };
        let height = px(ROW - 2.);
        let (field, subscription) = match self.editors.get(column).cloned().unwrap_or(ItemEditor::Text) {
            ItemEditor::Text => {
                let input = cx.new(|cx| {
                    let mut input = TextInput::new(window, cx).placeholder(placeholder);
                    input.set_value(text, window, cx);
                    input
                });
                let id = input.entity_id();
                let sub = cx.subscribe_in(&input, window, move |this: &mut Self, _, event: &TextInputEvent, window, cx| {
                    if matches!(event, TextInputEvent::Blur) {
                        this.blurred(id, window, cx);
                    }
                });
                (Field::Text(input), sub)
            }
            ItemEditor::Reference { kind, type_name, source, .. } => {
                let label = self.label.clone();
                let field = cx.new(|cx| {
                    let mut f = RefField::with_placeholder(label, kind, type_name, text, placeholder, source, window, cx);
                    f.set_height(height, cx);
                    f.set_enter_through(true);
                    f
                });
                let id = field.entity_id();
                let sub = cx.subscribe_in(&field, window, move |this: &mut Self, _, event: &RefEvent, window, cx| match event {
                    RefEvent::Commit(_) => this.committed(id, window, cx),
                    RefEvent::Follow(name) => cx.emit(LineListOpen(name.clone())),
                });
                (Field::Ref(field), sub)
            }
            ItemEditor::Suggest { source, available } => {
                let label = self.label.clone();
                let field = cx.new(|cx| {
                    let mut f = SuggestField::new(label, text, placeholder, window, cx);
                    f.set_height(height, cx);
                    f.set_enter_through(true);
                    f.set_source(source, available, cx);
                    f
                });
                let id = field.entity_id();
                let sub = cx.subscribe_in(&field, window, move |this: &mut Self, _, _: &SuggestEvent, window, cx| {
                    this.committed(id, window, cx);
                });
                (Field::Suggest(field), sub)
            }
        };
        self.subscriptions.push((field.id(), subscription));
        field
    }

    fn place_of(&self, id: EntityId) -> Option<Place> {
        if let Some(column) = self.add.iter().position(|f| f.id() == id) {
            return Some(Place { row: self.rows.len(), column });
        }
        self.rows.iter().enumerate().find_map(|(row, r)| r.fields.iter().position(|f| f.id() == id).map(|column| Place { row, column }))
    }

    fn field_at(&self, place: Place) -> Option<&Field> {
        if place.row == self.rows.len() { self.add.get(place.column) } else { self.rows.get(place.row)?.fields.get(place.column) }
    }

    fn focus_at(&self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let place = Place { row: place.row.min(self.rows.len()), column: place.column.min(self.columns() - 1) };
        if let Some(field) = self.field_at(place) {
            field.focus(window, cx);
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
                let leaving_to_partner = self.add.iter().any(|f| f.focus_handle(cx).is_focused(window));
                if !leaving_to_partner {
                    self.commit_add(window, cx);
                }
            }
            None => {}
        }
    }

    /// A reference or suggest field committed a name (Enter, a pick, or leaving it after typing).
    fn committed(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        match self.place_of(id) {
            Some(place) if place.row < self.rows.len() => {
                self.commit_row(place.row, window, cx);
            }
            Some(place) => {
                let had_keyboard = self.field_at(place).is_some_and(|f| f.focus_handle(cx).is_focused(window));
                let partner_has_it = self.add.iter().any(|f| f.focus_handle(cx).is_focused(window));
                if self.commit_add(window, cx) && (had_keyboard || partner_has_it) {
                    self.focus_at(Place { row: self.rows.len(), column: 0 }, window, cx);
                }
            }
            None => {}
        }
    }

    /// Commits row `row`'s typing. Returns whether the row is still there (an emptied item is removed).
    fn commit_row(&mut self, row: usize, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.rows.get(row) else { return false };
        let texts: Vec<SharedString> = r.fields.iter().map(|f| SharedString::from(f.text(cx).trim().to_string())).collect();
        if texts.iter().all(|t| t.is_empty()) {
            self.remove(row, cx);
            return false;
        }
        let item = LineItem { text: texts[0].clone(), second: texts.get(1).cloned() };
        if item != r.item {
            self.rows[row].item = item;
            self.revalidate(cx);
            cx.emit(LineListEvent::Change(self.items()));
        }
        true
    }

    /// Appends the Add field's text as an item (trimmed) and empties it. Returns whether it added.
    fn commit_add(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let texts: Vec<SharedString> = self.add.iter().map(|f| SharedString::from(f.text(cx).trim().to_string())).collect();
        if texts.iter().any(|t| t.is_empty()) {
            return false;
        }
        let item = LineItem { text: texts[0].clone(), second: texts.get(1).cloned() };
        let fields: Vec<_> =
            Self::texts(&item).into_iter().take(self.columns()).enumerate().map(|(c, t)| self.new_field_in(t, c, window, cx)).collect();
        self.rows.push(Row { fields, item });
        for field in self.add.clone() {
            field.set_value("".into(), window, cx);
        }
        self.revalidate(cx);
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
            self.subscriptions.retain(|(id, _)| *id != field.id());
        }
        self.revalidate(cx);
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
        if field.text(cx) == committed {
            return false;
        }
        field.set_value(committed, window, cx);
        true
    }

    /// `bare`: a text field drawn without its own box, for the empty list's dashed placeholder to frame.
    fn render_field(&self, field: &Field, name: SharedString, bare: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = field.id();
        let inner = match field {
            Field::Text(f) if bare => super::mono_input(TextBox::new(f).aria_label(name).appearance(false), px(ROW - 2.)).into_any_element(),
            Field::Text(f) => super::mono_input(TextBox::new(f).aria_label(name).ghost(!self.add.iter().any(|a| a.id() == id)), px(ROW - 2.)).into_any_element(),
            Field::Ref(f) => {
                f.update(cx, |f, cx| f.set_label(name, cx));
                f.clone().into_any_element()
            }
            Field::Suggest(f) => {
                f.update(cx, |f, cx| f.set_label(name, cx));
                f.clone().into_any_element()
            }
        };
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
                let empty = this.field_at(place).is_some_and(|f| f.text(cx).is_empty());
                if place.row < this.rows.len() && empty {
                    cx.stop_propagation();
                    this.remove(place.row, cx);
                    this.focus_at(Place { row: place.row, column: 0 }, window, cx);
                }
            }))
            .child(inner)
            .into_any_element()
    }

    /// One item: its field(s) and ✕.
    fn render_line(&self, i: usize, room: gpui_kit::Pixels, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = Theme::get(cx).palette;
        let row = &self.rows[i];
        let focused = row.fields.iter().any(|f| f.focus_handle(cx).is_focused(window));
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
                self.render_field(f, name.into(), false, cx)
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
        // An empty single-line list is one dashed placeholder row at field height that reads as an action.
        let placeholder = self.rows.is_empty() && self.add.len() == 1 && matches!(self.add[0], Field::Text(_));
        let add_fields: Vec<AnyElement> = self
            .add
            .clone()
            .iter()
            .enumerate()
            .map(|(c, f)| self.render_field(f, self.placeholders[c].clone(), placeholder, cx))
            .collect();
        let add = div().id("add").flex_none().flex().items_center().gap(px(4.)).pr(room);
        lines.push(if placeholder {
            add.h(super::field_height())
                .px(px(8.))
                .rounded(Radius::Sm.px())
                .border_1()
                .border_dashed()
                .border_color(p.border_strong.hsla())
                .hover(move |s| s.bg(p.sunken.hsla()))
                .text_color(p.subtle.hsla())
                .child(Icon::Plus.xsmall())
                .children(add_fields)
                .into_any_element()
        } else {
            add.h(px(ROW))
                .children(add_fields)
                // The Add row keeps ✕'s column so the fields line up.
                .child(div().flex_none().w(px(20.)))
                .into_any_element()
        });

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
