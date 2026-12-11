//! The menu surface Titanium owns: a list of [`MenuEntry`] lines with a highlight, submenus, the keyboard, and the
//! three places it opens from (a button's dropdown, a menu bar name, a right-click). It stands on base's `Popup` and
//! `Positioner` for placement; nothing here is Kit's styled `PopupMenu`.
//!
//! Behaviour carried over from Apex's patches to Kit's menu (docs/kit-notes.md, "Menus"):
//! - an item stays invocable for UI Automation: it never sets an aria selected state, so AccessKit gives it Invoke;
//! - a submenu line opens on a click, so it has an action for UI Automation too;
//! - Enter or a click on an element line that has a `confirm` handler runs it and leaves the menu open.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::base::{ElementExt as _, TestSupportExt as _};
use gpui_kit::AsKeystroke as _;
use gpui_kit::base::actions::{Cancel, Confirm, SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::{
    Action, Anchor, AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, DismissEvent, Element, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement,
    IntoElement, KeyBinding, Keystroke, LayoutId, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Position, Render,
    Role, SharedString, StatefulInteractiveElement, Style, StyleRefinement, Styled, Subscription, WeakEntity, Window, anchored,
    deferred, div, px,
};

use crate::elevation::{Elevate as _, Elevation};
use crate::menu::MenuEntry;
use crate::theme::Theme;
use crate::tokens::{Radius, Text};

/// A line's height. Headers are a little shorter and sit their label on the bottom, close to what they head.
const LINE: f32 = 28.;
const HEADER: f32 = 24.;
/// How far the lines sit in from the surface's rim, all round, so a highlight never meets the rounded corner.
pub(crate) const INSET: f32 = 4.;
/// The submenu's first line lines up with the line it hangs from: back by the rim and the inset.
const SUB_SHIFT: f32 = 1. + INSET;

const CONTEXT: &str = "TiMenu";

/// Deferred paint priority of a top-level menu; a submenu is one above its parent.
const PRIORITY: usize = gpui_kit::base::POPUP_PRIORITY;

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
        KeyBinding::new("left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("right", SelectRight, Some(CONTEXT)),
    ]);
}

/// One open menu (or submenu).
pub(crate) struct MenuView {
    entries: Rc<Vec<MenuEntry>>,
    focus: FocusHandle,
    selected: Option<usize>,
    /// Shortcuts shown beside items resolve against this focus, and an item's action is dispatched from it.
    action_context: Option<FocusHandle>,
    /// What had focus before the menu opened; it gets it back on dismiss unless an item moved focus on.
    previous_focus: Option<FocusHandle>,
    parent: Option<WeakEntity<MenuView>>,
    submenu: Option<(usize, Entity<MenuView>)>,
    /// Which side and how far in the open submenu hangs, worked out from where this menu sits in the window.
    sub_anchor: (Anchor, Pixels),
    bounds: Bounds<Pixels>,
    /// A press inside this area (the trigger that opened the menu) is not "outside": the trigger handles it itself.
    keep_area: Option<Rc<Cell<Bounds<Pixels>>>>,
    priority: usize,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for MenuView {}

impl Focusable for MenuView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MenuView {
    pub(crate) fn new(entries: Rc<Vec<MenuEntry>>, action_context: Option<FocusHandle>, window: &Window, cx: &mut Context<Self>) -> Self {
        Self {
            entries,
            focus: cx.focus_handle(),
            selected: None,
            action_context,
            previous_focus: window.focused(cx),
            parent: None,
            submenu: None,
            sub_anchor: (Anchor::TopLeft, px(0.)),
            bounds: Bounds::default(),
            keep_area: None,
            priority: PRIORITY,
            _subs: Vec::new(),
        }
    }

    /// Builds a menu entity and gives it the keyboard.
    pub(crate) fn open(
        entries: Rc<Vec<MenuEntry>>,
        action_context: Option<FocusHandle>,
        keep_area: Option<Rc<Cell<Bounds<Pixels>>>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<MenuView> {
        let menu = cx.new(|cx| {
            let mut menu = MenuView::new(entries, action_context, window, cx);
            menu.keep_area = keep_area;
            menu
        });
        menu.focus_handle(cx).focus(window, cx);
        menu
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Draws line `ix` highlighted without opening anything, for the gallery's menu at rest.
    pub(crate) fn highlighted(mut self, ix: usize) -> Self {
        self.selected = Some(ix);
        self
    }

    fn clickable(entry: &MenuEntry) -> bool {
        match entry {
            MenuEntry::Item { disabled, .. } => disabled.is_none(),
            MenuEntry::Element { .. } | MenuEntry::Submenu { .. } => true,
            MenuEntry::Separator | MenuEntry::Header(_) => false,
        }
    }

    fn context(&self, cx: &App) -> Option<FocusHandle> {
        self.action_context.clone().or_else(|| self.parent.as_ref()?.upgrade()?.read(cx).context(cx))
    }

    fn select(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected == ix {
            return;
        }
        self.selected = ix;
        // Moving the highlight off a submenu line closes its submenu; onto one opens it.
        if let Some((open, _)) = &self.submenu
            && ix != Some(*open)
        {
            self.submenu = None;
        }
        if let Some(i) = ix
            && self.submenu.is_none()
            && let Some(MenuEntry::Submenu { entries, .. }) = self.entries.get(i)
        {
            let entries = Rc::new(entries.clone());
            let parent = cx.entity().downgrade();
            let (context, priority) = (self.context(cx), self.priority + 1);
            let child = cx.new(|cx| {
                let mut child = MenuView::new(entries, context, window, cx);
                child.parent = Some(parent);
                child.priority = priority;
                child
            });
            self.submenu = Some((i, child));
        }
        cx.notify();
    }

    fn move_by(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let clickable: Vec<usize> = self.entries.iter().enumerate().filter(|(_, e)| Self::clickable(e)).map(|(i, _)| i).collect();
        if clickable.is_empty() {
            return;
        }
        let next = match (self.selected, forward) {
            (None, true) => clickable[0],
            (None, false) => *clickable.last().unwrap_or(&0),
            (Some(at), true) => clickable.iter().copied().find(|i| *i > at).unwrap_or(clickable[0]),
            (Some(at), false) => clickable.iter().rev().copied().find(|i| *i < at).unwrap_or(*clickable.last().unwrap_or(&0)),
        };
        self.select(Some(next), window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.move_by(false, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.move_by(true, window, cx);
    }

    /// Right on a submenu line enters it. Elsewhere the key goes on to the menu bar, which moves along its names.
    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.sub_anchor.0 == Anchor::TopLeft || self.sub_anchor.0 == Anchor::BottomLeft {
            if self.enter_submenu(window, cx) {
                return;
            }
        } else if self.leave_to_parent(window, cx) {
            return;
        }
        if self.parent.is_none() {
            cx.propagate();
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.sub_anchor.0 == Anchor::TopRight || self.sub_anchor.0 == Anchor::BottomRight {
            if self.enter_submenu(window, cx) {
                return;
            }
        } else if self.leave_to_parent(window, cx) {
            return;
        }
        if self.parent.is_none() {
            cx.propagate();
        }
    }

    fn enter_submenu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((_, child)) = self.submenu.clone() else { return false };
        child.update(cx, |child, cx| {
            child.select(None, window, cx);
            child.move_by(true, window, cx);
            child.focus.focus(window, cx);
        });
        true
    }

    /// In a submenu, the key that points back at the parent returns the keyboard to it.
    fn leave_to_parent(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(parent) = self.parent.as_ref().and_then(WeakEntity::upgrade) else { return false };
        self.selected = None;
        parent.update(cx, |parent, cx| {
            parent.focus.focus(window, cx);
            cx.notify();
        });
        true
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else { return };
        match self.entries.get(ix).cloned() {
            Some(MenuEntry::Item { handler, disabled: None, .. }) => {
                handler(window, cx);
                self.dismiss(&Cancel, window, cx);
            }
            Some(MenuEntry::Element { confirm: Some(confirm), .. }) => {
                // A line that updates in place (Check now): the handler runs and the menu stays (AP-UPD-10).
                confirm(window, cx);
                cx.notify();
            }
            Some(MenuEntry::Element { .. }) => self.dismiss(&Cancel, window, cx),
            Some(MenuEntry::Submenu { .. }) => {
                // A click or Enter on a submenu line opens it, so it has an action for UI Automation.
                self.enter_submenu(window, cx);
            }
            _ => {}
        }
    }

    /// Closes this menu and every menu above it.
    fn dismiss(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = None;
        cx.emit(DismissEvent);
        // Focus goes back unless an item's handler already moved it (a dialog took it).
        let moved_away = window.focused(cx).is_some() && !self.focus.contains_focused(window, cx);
        if !moved_away && let Some(handle) = self.previous_focus.as_ref().or(self.action_context.as_ref()) {
            window.focus(handle, cx);
        }
        if let Some(parent) = self.parent.clone() {
            _ = parent.update(cx, |parent, cx| parent.dismiss(&Cancel, window, cx));
        }
    }

    fn mouse_down_out(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.parent.as_ref().and_then(WeakEntity::upgrade)
            && parent.read(cx).bounds.contains(&event.position)
        {
            return;
        }
        // A press on the trigger belongs to the trigger (it closes the menu itself).
        if self.keep_area.as_ref().is_some_and(|area| area.get().contains(&event.position)) {
            return;
        }
        // An open submenu may be the thing pressed; it decides for itself.
        if self.submenu.is_some() {
            return;
        }
        self.dismiss(&Cancel, window, cx);
    }

    fn submenu_side(&mut self, window: &Window) {
        let b = self.bounds;
        let (anchor, left) = if px(500.) + b.origin.x > window.bounds().size.width {
            (Anchor::TopRight, -px(16.))
        } else {
            (Anchor::TopLeft, b.size.width - px(8.))
        };
        let near_bottom = b.origin.y + b.size.height > window.bounds().size.height;
        self.sub_anchor = if near_bottom { (anchor.other_side_along(gpui_kit::Axis::Vertical), left) } else { (anchor, left) };
    }

    fn binding(&self, action: &dyn Action, window: &Window, cx: &App) -> Option<SharedString> {
        let find = |handle: &FocusHandle| window.highest_precedence_binding_for_action_in(action, handle);
        let binding = self
            .context(cx)
            .as_ref()
            .and_then(find)
            .or_else(|| find(&self.focus))
            // On the menu's first frame its own handle isn't in the drawn tree yet; what had focus when it opened is,
            // so the keys show from the first frame instead of popping in on the second.
            .or_else(|| self.previous_focus.as_ref().and_then(find))
            .or_else(|| window.highest_precedence_binding_for_action_in_context(action, gpui_kit::KeyContext::default()))?;
        Some(key_label(binding.keystrokes().first()?.as_keystroke()).into())
    }
}

/// Windows spelling of a keystroke: Ctrl+Shift+S.
pub(crate) fn key_label(key: &Keystroke) -> String {
    let mut parts: Vec<String> = Vec::new();
    if key.modifiers.control {
        parts.push("Ctrl".into());
    }
    if key.modifiers.alt {
        parts.push("Alt".into());
    }
    if key.modifiers.shift {
        parts.push("Shift".into());
    }
    if key.modifiers.platform {
        parts.push("Win".into());
    }
    parts.push(match key.key.as_str() {
        "backspace" => "Backspace".into(),
        "delete" => "Delete".into(),
        "escape" => "Esc".into(),
        "enter" => "Enter".into(),
        "space" => "Space".into(),
        "pagedown" => "Page Down".into(),
        "pageup" => "Page Up".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "tab" => "Tab".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    });
    parts.join("+")
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.submenu_side(window);
        let p = Theme::get(cx).palette;
        let (fg, muted, subtle, hover, border) =
            (Theme::hsla(p.fg), Theme::hsla(p.muted), Theme::hsla(p.subtle), Theme::hsla(p.hover), Theme::hsla(p.border));
        let view = cx.entity();
        let has_icon_column = self.entries.iter().any(|e| matches!(e, MenuEntry::Item { checked: true, .. } | MenuEntry::Item { icon: Some(_), .. }));
        let last = self.entries.len().saturating_sub(1);
        let entries = self.entries.clone();

        let mut items = div().id("items").flex().flex_col().p(px(INSET)).gap_y(px(1.)).min_w(px(160.)).max_w(px(500.));
        for (ix, entry) in entries.iter().enumerate() {
            // The last line is dropped if it is a separator.
            if ix == last && matches!(entry, MenuEntry::Separator) {
                continue;
            }
            let selected = self.selected == Some(ix);
            let row = div()
                .id(("menu-item", ix))
                .test_support()
                .role(Role::MenuItem)
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .gap_x_2()
                .px(px(8.))
                .py_0()
                .text_size(px(Text::Body.size_px()))
                .line_height(px(Text::Body.line_px()))
                .rounded(Radius::Xs.px())
                .text_color(fg);
            let hoverable = Self::clickable(entry);
            let row = if hoverable {
                row.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered {
                        // Pointing elsewhere closes the open submenu: take back the keyboard the submenu may hold.
                        if this.selected != Some(ix)
                            && this.submenu.as_ref().is_some_and(|(_, sub)| sub.focus_handle(cx).contains_focused(window, cx))
                        {
                            this.focus.focus(window, cx);
                        }
                        this.select(Some(ix), window, cx);
                    } else if this.selected == Some(ix)
                        && !matches!(this.entries.get(ix), Some(MenuEntry::Submenu { .. }))
                        && !window.last_input_was_keyboard()
                    {
                        this.select(None, window, cx);
                    }
                }))
                .when_selected(selected, hover, fg)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.select(Some(ix), window, cx);
                    this.confirm(&Confirm { secondary: false }, window, cx);
                }))
            } else {
                row
            };
            let icon_slot = |icon: Option<AnyElement>| -> Option<AnyElement> {
                // One column for ticks, dots and glyphs, the same width on every line, so labels start together.
                has_icon_column.then(|| div().size(px(16.)).flex_none().flex().items_center().justify_center().children(icon).into_any_element())
            };
            let row = match entry {
                // A quiet hairline across the lines' own width: inset like the highlights, never touching the rim.
                MenuEntry::Separator => div()
                    .id(("menu-sep", ix))
                    .flex_none()
                    .py(px(3.))
                    .px(px(4.))
                    .child(div().h(px(1.)).bg(border))
                    .into_any_element(),
                MenuEntry::Header(label) => row
                    .h(px(HEADER))
                    .items_end()
                    .pb(px(3.))
                    .text_color(subtle)
                    .text_size(px(Text::Micro.size_px()))
                    .line_height(px(Text::Micro.line_px()))
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .cursor_default()
                    .aria_label(label.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_x_2()
                            .children(icon_slot(None))
                            .child(div().flex_1().child(label.clone())),
                    )
                    .into_any_element(),
                MenuEntry::Item { label, checked, radio, disabled, keys, hint, detail, icon, .. } => {
                    let name = match hint {
                        Some(hint) => SharedString::from(format!("{label} ({hint})")),
                        None => label.clone(),
                    };
                    // Why it's disabled is a tooltip, not part of the row's text: the row reads as its command.
                    let row = match disabled.clone() {
                        Some(reason) => row.tooltip(move |window, cx| crate::tooltip::view(reason.clone(), window, cx)),
                        None => row,
                    };
                    crate::chase_hints::menu_item(&name, *checked, disabled.is_some());
                    let mark = if let Some(icon) = icon {
                        let view = icon.small();
                        let accent = Theme::hsla(p.accent);
                        Some(if *checked { view.text_color(accent) } else { view }.into_any_element())
                    } else if *checked {
                        Some(if *radio { crate::icon::Icon::Dot } else { crate::icon::Icon::Check }.xsmall().into_any_element())
                    } else {
                        None
                    };
                    let key = keys.as_ref().and_then(|a| self.binding(a.as_ref(), window, cx));
                    let mono = Text::MonoSmall.metrics().3;
                    let text = match detail {
                        Some(detail) => div()
                            .flex()
                            .items_baseline()
                            .gap(px(8.))
                            .child(name.clone())
                            .child(div().font_family(mono.family()).text_color(muted).child(detail.clone()))
                            .into_any_element(),
                        None => div().child(name.clone()).into_any_element(),
                    };
                    // Shortcuts sit right-aligned in the column the submenu chevrons use, quiet and in the data face.
                    row.h(px(LINE))
                        .when_disabled(disabled.is_some(), subtle)
                        .aria_label(name)
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .gap_x_2()
                                .children(icon_slot(mark))
                                .child(div().flex().flex_1().gap_6().items_center().justify_between().child(text).children(key.map(|k| {
                                    div().flex_none().text_color(muted).text_size(px(Text::MonoSmall.size_px())).font_family(mono.family()).child(k)
                                }))),
                        )
                        .into_any_element()
                }
                MenuEntry::Element { render, keep_open, .. } => {
                    let mut line = render(window, cx);
                    if *keep_open {
                        // The row's own click would close the menu after the line's handler ran: stop it here.
                        line = div().w_full().child(line).on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation()).into_any_element();
                    }
                    row.child(div().flex().flex_1().min_h(px(LINE)).items_center().gap_x_2().children(icon_slot(None)).child(line))
                        .into_any_element()
                }
                MenuEntry::Submenu { label, .. } => {
                    let mut row = row.aria_label(label.clone()).items_start().child(
                        div().flex().min_h(px(LINE)).size_full().items_center().gap_x_2().children(icon_slot(None)).child(
                            div()
                                .flex()
                                .flex_1()
                                .gap_6()
                                .items_center()
                                .justify_between()
                                .child(label.clone())
                                .child(crate::icon::Icon::ChevronRight.xsmall().text_color(if selected { fg } else { subtle })),
                        ),
                    );
                    if let Some((open, child)) = &self.submenu
                        && *open == ix
                    {
                        let (anchor, left) = self.sub_anchor;
                        let bottom = matches!(anchor, Anchor::BottomLeft | Anchor::BottomRight);
                        row = row.child(
                            deferred(
                                anchored()
                                    .anchor(anchor)
                                    .child(
                                        div()
                                            .id("submenu")
                                            .test_support()
                                            .occlude()
                                            .when_bottom(bottom)
                                            .left(left)
                                            .child(child.clone()),
                                    )
                                    .snap_to_window_with_margin(px(4.)),
                            )
                            .with_priority(self.priority + 1),
                        );
                    }
                    row.into_any_element()
                }
            };
            items = items.child(row);
        }
        div()
            .id("popup-menu")
            .test_support()
            .role(Role::Menu)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.dismiss(&Cancel, window, cx)))
            .on_mouse_down_out(cx.listener(Self::mouse_down_out))
            .elevated(Elevation::Popover, cx)
            .text_color(fg)
            .relative()
            .occlude()
            .child(items.on_prepaint(move |bounds, _, cx| view.update(cx, |menu, _| menu.bounds = bounds)))
    }
}

/// Small conditional styling the menu's rows share.
trait RowStyle: Sized {
    fn when_selected(self, selected: bool, bg: gpui_kit::Hsla, fg: gpui_kit::Hsla) -> Self;
    fn when_disabled(self, disabled: bool, subtle: gpui_kit::Hsla) -> Self;
    fn when_bottom(self, bottom: bool) -> Self;
}

impl<T: Styled + InteractiveElement + Sized> RowStyle for T {
    fn when_selected(self, selected: bool, bg: gpui_kit::Hsla, fg: gpui_kit::Hsla) -> Self {
        let this = self.hover(move |s| s.bg(bg).text_color(fg));
        if selected { this.bg(bg).text_color(fg) } else { this }
    }

    fn when_disabled(self, disabled: bool, subtle: gpui_kit::Hsla) -> Self {
        if disabled { self.text_color(subtle).cursor_default() } else { self }
    }

    fn when_bottom(self, bottom: bool) -> Self {
        if bottom { self.bottom(px(-SUB_SHIFT)) } else { self.top(px(-SUB_SHIFT)) }
    }
}

// ── Where menus open from ──────────────────────────────────────────────────

/// What a dropdown trigger needs to keep between frames.
#[derive(Default)]
pub(crate) struct DropdownState {
    menu: Option<Entity<MenuView>>,
    _dismissed: Option<Subscription>,
    area: Rc<Cell<Bounds<Pixels>>>,
}

/// Wraps `trigger` so pressing it opens `entries` as a menu under it. `build` receives the click handler the trigger
/// must call when it is pressed or activated from the keyboard (so the button advertises Invoke to UI Automation).
#[derive(gpui_kit::IntoElement)]
pub(crate) struct Dropdown {
    id: ElementId,
    entries: Rc<Vec<MenuEntry>>,
    trigger: Box<dyn FnOnce(Rc<dyn Fn(&mut Window, &mut App)>) -> AnyElement>,
    anchor: Anchor,
}

impl Dropdown {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        entries: Rc<Vec<MenuEntry>>,
        trigger: impl FnOnce(Rc<dyn Fn(&mut Window, &mut App)>) -> AnyElement + 'static,
    ) -> Self {
        Dropdown { id: id.into(), entries, trigger: Box::new(trigger), anchor: Anchor::TopLeft }
    }
}

impl gpui_kit::RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state((self.id.clone(), "dropdown"), cx, |_, _| DropdownState::default());
        let toggle: Rc<dyn Fn(&mut Window, &mut App)> = {
            let state = state.clone();
            let entries = self.entries.clone();
            Rc::new(move |window, cx| {
                let open = state.read(cx).menu.is_some();
                if open {
                    state.update(cx, |s, cx| {
                        s.menu = None;
                        s._dismissed = None;
                        cx.notify();
                    });
                    return;
                }
                let area = state.read(cx).area.clone();
                let menu = MenuView::open(entries.clone(), None, Some(area), window, cx);
                let dismissed = window.subscribe(&menu, cx, {
                    let state = state.downgrade();
                    move |_, _: &DismissEvent, window, cx| {
                        let state = state.clone();
                        window.defer(cx, move |_, cx| {
                            _ = state.update(cx, |s, cx| {
                                s.menu = None;
                                s._dismissed = None;
                                cx.notify();
                            });
                        });
                    }
                });
                state.update(cx, |s, cx| {
                    s.menu = Some(menu);
                    s._dismissed = Some(dismissed);
                    cx.notify();
                });
            })
        };
        let trigger = (self.trigger)(toggle);
        let area = state.read(cx).area.clone();
        let mut popup = gpui_kit::base::Popup::new((self.id, "host"), trigger).anchor(self.anchor).on_position(move |_, trigger| area.set(trigger));
        if let Some(menu) = state.read(cx).menu.clone() {
            popup = popup.content(div().mt(px(4.)).child(menu));
        }
        popup
    }
}

// ── Right-click ────────────────────────────────────────────────────────────

/// Adds a Titanium right-click menu to any interactive element. Replaces Kit's `ContextMenuExt`.
pub(crate) trait ContextMenuExt: InteractiveElement + ParentElement + Styled + Sized {
    #[track_caller]
    fn context_menu(self, entries: Rc<Vec<MenuEntry>>) -> ContextMenu<Self> {
        self.context_menu_with(Rc::new(move |_, _| entries.clone()))
    }

    /// The entries are worked out when the menu opens (they may depend on where the press landed).
    #[track_caller]
    fn context_menu_with(mut self, entries: MenuSource) -> ContextMenu<Self> {
        let caller = std::panic::Location::caller();
        let id = self
            .interactivity()
            .element_id
            .clone()
            .map(|id| ElementId::Name(format!("context-menu-{id:?}").into()))
            .unwrap_or_else(|| ElementId::CodeLocation(*caller));
        ContextMenu { id, element: Some(self), entries, ignore_style: StyleRefinement::default(), fallback: false, except: None }
    }
}

thread_local! {
    /// Where the last row-level (non-fallback) menu was asked for. A fallback menu behind it stands down.
    static CLAIMED: Cell<Option<Point<Pixels>>> = const { Cell::new(None) };
}

/// Whether a fallback menu asked for at `position` should open: no row-level menu claimed that press.
pub(crate) fn fallback_may_open(position: Point<Pixels>) -> bool {
    CLAIMED.with(Cell::get) != Some(position)
}

#[cfg(test)]
pub(crate) fn claim_for_test(position: Point<Pixels>) {
    CLAIMED.with(|c| c.set(Some(position)));
}

/// A list-level menu: the right-click on a list's empty area or a list with no rows. Rows with a menu of their own
/// win; this one opens only where no row-level Titanium menu took the press.
pub(crate) fn area_menu<E: InteractiveElement + ParentElement + Styled + IntoElement + 'static>(element: E, entries: MenuSource) -> ContextMenu<E> {
    let mut menu = element.context_menu_with(entries);
    menu.fallback = true;
    menu
}

impl<E: InteractiveElement + ParentElement + Styled> ContextMenuExt for E {}

pub(crate) type MenuSource = Rc<dyn Fn(&mut Window, &mut App) -> Rc<Vec<MenuEntry>>>;

pub(crate) struct ContextMenu<E> {
    id: ElementId,
    element: Option<E>,
    entries: MenuSource,
    ignore_style: StyleRefinement,
    fallback: bool,
    except: Option<MenuExcept>,
}

/// A part of an element its right-click menu leaves alone (see [`ContextMenu::except`]): the part's bounds, set as it
/// is drawn.
pub(crate) type MenuExcept = Rc<Cell<Option<Bounds<Pixels>>>>;

impl<E> ContextMenu<E> {
    /// A right press inside `zone` doesn't open this menu: what is drawn there has a menu of its own (a text box's
    /// Cut, Copy and Paste).
    pub(crate) fn except(mut self, zone: MenuExcept) -> Self {
        self.except = Some(zone);
        self
    }
}

#[derive(Default)]
struct Shared {
    menu: Option<Entity<MenuView>>,
    open: bool,
    position: Point<Pixels>,
    _dismissed: Option<Subscription>,
}

#[derive(Default)]
pub(crate) struct ContextState {
    element: Option<AnyElement>,
    draws: Rc<Cell<bool>>,
    shared: Rc<RefCell<Shared>>,
}

impl<E: ParentElement> ParentElement for ContextMenu<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        if let Some(element) = &mut self.element {
            element.extend(elements);
        }
    }
}

impl<E: Styled> Styled for ContextMenu<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        match &mut self.element {
            Some(element) => element.style(),
            None => &mut self.ignore_style,
        }
    }
}

impl<E: ParentElement + Styled + IntoElement + 'static> IntoElement for ContextMenu<E> {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

/// The menu's layer: an empty absolute placeholder in the trigger's layout, painting the menu above everything.
struct MenuLayer {
    draws: Rc<Cell<bool>>,
    menu: Entity<MenuView>,
    position: Point<Pixels>,
    built: Option<AnyElement>,
}

impl IntoElement for MenuLayer {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for MenuLayer {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (window.request_layout(Style { position: Position::Absolute, ..Style::default() }, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        if !self.draws.get() {
            return;
        }
        let mut layer = deferred(
            anchored().child(
                div()
                    .w(window.bounds().size.width)
                    .h(window.bounds().size.height)
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .child(anchored().position(self.position).snap_to_window_with_margin(px(8.)).anchor(Anchor::TopLeft).child(self.menu.clone())),
            ),
        )
        .with_priority(PRIORITY)
        .into_any();
        layer.prepaint_as_root(bounds.origin, window.viewport_size().into(), window, cx);
        self.built = Some(layer);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        if let Some(layer) = &mut self.built {
            layer.paint(window, cx);
        }
    }
}

impl<E: ParentElement + Styled + IntoElement + 'static> Element for ContextMenu<E> {
    type RequestLayoutState = ContextState;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ContextState) {
        window.with_optional_element_state::<ContextState, _>(id, |state, window| {
            let state = state.flatten().unwrap_or_default();
            let (position, open, menu) = {
                let shared = state.shared.borrow();
                (shared.position, shared.open, shared.menu.clone())
            };
            let draws = Rc::new(Cell::new(false));
            let layer = menu.filter(|m| open && !m.read(cx).is_empty()).map(|menu| MenuLayer { draws: draws.clone(), menu, position, built: None });
            let mut element = match self.element.take() {
                Some(element) => element.children(layer).into_any_element(),
                // GPUI lays an element out once per frame; a second layout has nothing left to draw.
                None => div().into_any_element(),
            };
            let layout = element.request_layout(window, cx);
            let next = ContextState { element: Some(element), draws, shared: state.shared.clone() };
            ((layout, next), Some(state))
        })
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, state: &mut ContextState, window: &mut Window, cx: &mut App) -> Hitbox {
        let position = state.shared.borrow().position;
        state.draws.set(bounds.contains(&position));
        if let Some(element) = &mut state.element {
            element.prepaint(window, cx);
        }
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, state: &mut ContextState, hitbox: &mut Hitbox, window: &mut Window, cx: &mut App) {
        let shared = state.shared.clone();
        let entries = self.entries.clone();
        let fallback = self.fallback;
        let except = self.except.clone();
        if let Some(element) = &mut state.element {
            element.paint(window, cx);
        }
        let hitbox = hitbox.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Right && hitbox.is_hovered(window) {
                if except.as_ref().and_then(|zone| zone.get()).is_some_and(|zone| zone.contains(&event.position)) {
                    return;
                }
                if fallback {
                    // Row menus register after this one; decide once the press has reached them all.
                    let (shared, entries, position) = (shared.clone(), entries.clone(), event.position);
                    window.defer(cx, move |window, cx| {
                        if fallback_may_open(position) {
                            open_at(&shared, &entries, position, window, cx);
                        }
                    });
                } else {
                    CLAIMED.with(|c| c.set(Some(event.position)));
                    open_at(&shared, &entries, event.position, window, cx);
                }
            }
        });
    }
}

fn open_at(shared: &Rc<RefCell<Shared>>, entries: &MenuSource, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    {
        let mut s = shared.borrow_mut();
        s.menu = None;
        s._dismissed = None;
        s.position = position;
        s.open = true;
    }
    // Built after pointer dispatch, so the press that asked for it has finished with focus.
    window.defer(cx, {
        let (shared, entries) = (shared.clone(), entries.clone());
        move |window, cx| {
            let entries = entries(window, cx);
            let menu = MenuView::open(entries, None, None, window, cx);
            let dismissed = window.subscribe(&menu, cx, {
                let shared = Rc::downgrade(&shared);
                move |_, _: &DismissEvent, window, cx| {
                    let shared = shared.clone();
                    window.defer(cx, move |window, _| {
                        if let Some(shared) = shared.upgrade() {
                            let mut s = shared.borrow_mut();
                            s.open = false;
                            s.menu = None;
                            s._dismissed = None;
                        }
                        window.refresh();
                    });
                }
            });
            let mut s = shared.borrow_mut();
            s.menu = Some(menu);
            s._dismissed = Some(dismissed);
            drop(s);
            window.refresh();
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::TestAppContext;

    use super::*;

    fn entries(ran: &Rc<Cell<u32>>, confirmed: &Rc<Cell<u32>>) -> Rc<Vec<MenuEntry>> {
        let (ran, confirmed) = (ran.clone(), confirmed.clone());
        Rc::new(vec![
            MenuEntry::Header("Group".into()),
            MenuEntry::item("Run", move |_, _| ran.set(ran.get() + 1)),
            MenuEntry::Separator,
            MenuEntry::item("Off", |_, _| {}).disabled(Some("Not now")),
            MenuEntry::element(true, |_, _| gpui_kit::div().into_any_element()).on_confirm(move |_, _| confirmed.set(confirmed.get() + 1)),
            MenuEntry::submenu("More", vec![MenuEntry::item("Inner", |_, _| {})]),
        ])
    }

    #[gpui_kit::test]
    fn arrows_skip_headers_separators_and_disabled_lines_and_wrap(cx: &mut TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let ran = Rc::new(Cell::new(0));
        let window = cx.add_window(|window, cx| MenuView::new(entries(&ran, &Rc::default()), None, window, cx));
        let mut seen = Vec::new();
        for _ in 0..4 {
            window
                .update(cx, |menu, window, cx| {
                    menu.move_by(true, window, cx);
                    seen.push(menu.selected);
                })
                .expect("window");
        }
        assert_eq!(seen, vec![Some(1), Some(4), Some(5), Some(1)], "Run, the element, More, then back round to Run");
        window.update(cx, |menu, window, cx| {
            menu.move_by(false, window, cx);
            assert_eq!(menu.selected, Some(5), "up from the first wraps to the last");
        }).expect("window");
    }

    #[gpui_kit::test]
    fn an_item_runs_and_dismisses_but_a_confirmed_element_stays_open(cx: &mut TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let (ran, confirmed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let window = cx.add_window(|window, cx| MenuView::new(entries(&ran, &confirmed), None, window, cx));
        let dismissed = Rc::new(Cell::new(0));
        let menu = window.root(cx).expect("root");
        let _sub = cx.update(|cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&menu, move |_, _: &DismissEvent, _| dismissed.set(dismissed.get() + 1))
        });
        window.update(cx, |menu, window, cx| {
            menu.select(Some(4), window, cx);
            menu.confirm(&Confirm { secondary: false }, window, cx);
        }).expect("window");
        assert_eq!((confirmed.get(), dismissed.get()), (1, 0), "Enter on an element with a handler leaves the menu open");
        window.update(cx, |menu, window, cx| {
            menu.select(Some(1), window, cx);
            menu.confirm(&Confirm { secondary: false }, window, cx);
        }).expect("window");
        assert_eq!((ran.get(), dismissed.get()), (1, 1), "an item runs its handler, then the menu closes");
    }

    #[gpui_kit::test]
    fn a_submenu_line_opens_on_confirm_and_dismissing_it_closes_the_parent(cx: &mut TestAppContext) {
        cx.update(|cx| crate::init(crate::theme::ThemeId::Graphite, cx));
        let window = cx.add_window(|window, cx| MenuView::new(entries(&Rc::default(), &Rc::default()), None, window, cx));
        let menu = window.root(cx).expect("root");
        let dismissed = Rc::new(Cell::new(0));
        let _sub = cx.update(|cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&menu, move |_, _: &DismissEvent, _| dismissed.set(dismissed.get() + 1))
        });
        let child = window
            .update(cx, |menu, window, cx| {
                menu.select(Some(5), window, cx);
                menu.confirm(&Confirm { secondary: false }, window, cx);
                menu.submenu.as_ref().map(|(_, child)| child.clone())
            })
            .expect("window")
            .expect("a click or Enter on a submenu line opens it");
        cx.update_window(window.into(), |_, window, cx| {
            child.update(cx, |child, cx| {
                assert_eq!(child.selected, Some(0), "the keyboard enters the submenu on its first line");
                child.dismiss(&Cancel, window, cx);
            });
        })
        .expect("window");
        assert_eq!(dismissed.get(), 1, "closing a submenu closes the menu it hangs from");
    }
}
