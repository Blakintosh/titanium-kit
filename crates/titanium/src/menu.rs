//! Menus: `MenuButton` (a button that opens a menu) and `SplitButton` (an action plus a menu of modes).
//! Entries come from the app's command catalogue, so labels, checks and disabled reasons match the palette.

use std::cell::Cell;
use std::rc::Rc;

use crate::chrome_button::{ChromeButton, Size};
use gpui_kit::base::actions::{SelectLeft, SelectRight};
use gpui_kit::base::{ElementExt as _, Selectable as _};
use gpui_kit::{
    Action, AnyElement, Anchor, App, AppContext as _, Bounds, ClickEvent, Context, DismissEvent, ElementId, Entity, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, Subscription, Window, anchored, deferred, div,
};

use crate::button::{Button, ButtonKind};
use crate::icon::Icon;
use crate::menu_view::{Dropdown, MenuView};
use crate::tokens::ControlSize;

pub type MenuHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// An app-drawn menu line (see [`MenuEntry::Element`]).
pub type ElementRender = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// One line in a menu.
#[derive(Clone)]
pub enum MenuEntry {
    Item {
        label: SharedString,
        checked: bool,
        /// One of a group where exactly one is chosen (themes): the chosen one shows a dot, not a tick.
        radio: bool,
        /// Disabled entries say why (shown in the menu as a dimmed second line is not supported by Kit, so the
        /// reason becomes the item's label suffix: "Publish… — Fix 1 blocker").
        disabled: Option<SharedString>,
        /// The action this item's shortcut is bound to. The menu shows that binding beside the label ("Ctrl+N"), as
        /// Windows menus do; clicking still runs `handler`.
        keys: Option<Rc<dyn Action>>,
        /// A key the item answers to that isn't an action's binding ("Delete"): shown after the label in brackets.
        hint: Option<SharedString>,
        /// A second piece of text after the label, mono and faint (a subject's name beside its kind).
        detail: Option<SharedString>,
        /// A glyph before the label, in the column the check mark uses (a folded toolbar button keeps its icon). A checked
        /// item with an icon shows the icon in the accent colour instead of a tick.
        icon: Option<Icon>,
        handler: MenuHandler,
    },
    Separator,
    /// A non-clickable heading ("Build language").
    Header(SharedString),
    Submenu {
        label: SharedString,
        entries: Vec<MenuEntry>,
    },
    /// A line the app draws itself (a status line with a glyph, a button). It is drawn again on every redraw, so its
    /// content follows the app's state while the menu is open. With `keep_open`, a click on the line (its own handler
    /// runs) leaves the menu open, so the line can update in place.
    Element {
        render: ElementRender,
        keep_open: bool,
        /// What Enter does on the line when the keyboard has it selected; with it the menu stays open (the menu's own
        /// Enter would close it). Needs the patched gpui-component (Apex's vendor copy); without it Enter closes.
        confirm: Option<MenuHandler>,
    },
}

impl MenuEntry {
    /// An app-drawn line (see [`MenuEntry::Element`]).
    pub fn element(keep_open: bool, render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        MenuEntry::Element { render: Rc::new(render), keep_open, confirm: None }
    }

    /// What Enter does on an app-drawn line, leaving the menu open (a line that updates in place).
    pub fn on_confirm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        if let MenuEntry::Element { confirm, .. } = &mut self {
            *confirm = Some(Rc::new(handler));
        }
        self
    }

    pub fn item(label: impl Into<SharedString>, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        MenuEntry::Item { label: label.into(), checked: false, radio: false, disabled: None, keys: None, hint: None, detail: None, icon: None, handler: Rc::new(handler) }
    }

    /// Makes this item one of a radio group: when `chosen` it shows a dot, as Windows marks the current choice of a
    /// group (a theme), where [`MenuEntry::checked`] shows a tick.
    pub fn radio(mut self, chosen: bool) -> Self {
        if let MenuEntry::Item { checked, radio, .. } = &mut self {
            *checked = chosen;
            *radio = true;
        }
        self
    }

    pub fn checked(mut self, value: bool) -> Self {
        if let MenuEntry::Item { checked, .. } = &mut self {
            *checked = value;
        }
        self
    }

    pub fn disabled(mut self, reason: Option<impl Into<SharedString>>) -> Self {
        if let MenuEntry::Item { disabled, .. } = &mut self {
            *disabled = reason.map(Into::into);
        }
        self
    }

    /// Shows the key bound to `action` beside the label. The binding itself is the app's; the menu reads it, so the
    /// two can't disagree.
    pub fn keys(mut self, action: Option<Box<dyn Action>>) -> Self {
        if let MenuEntry::Item { keys, .. } = &mut self {
            *keys = action.map(Rc::from);
        }
        self
    }

    /// Names a key the item answers to without a binding of its own, after the label: "Use the model's material
    /// (Delete)".
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        if let MenuEntry::Item { hint, .. } = &mut self {
            *hint = Some(text.into());
        }
        self
    }

    /// Text after the label in the mono face, faint: `Model  ·  name` drawn as a label and a detail.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        if let MenuEntry::Item { detail, .. } = &mut self {
            *detail = Some(text.into());
        }
        self
    }

    /// A glyph before the label (see the `icon` field of [`MenuEntry::Item`]).
    pub fn icon(mut self, glyph: Icon) -> Self {
        if let MenuEntry::Item { icon, .. } = &mut self {
            *icon = Some(glyph);
        }
        self
    }

    pub fn submenu(label: impl Into<SharedString>, entries: Vec<MenuEntry>) -> Self {
        MenuEntry::Submenu { label: label.into(), entries }
    }
}

/// Shift+F10 or the Menu key: the keyboard's right-click on Windows.
pub fn is_menu_key(k: &gpui_kit::Keystroke) -> bool {
    let m = &k.modifiers;
    (k.key == "f10" && m.shift && !m.control && !m.alt && !m.platform) || (k.key == "menu" && !m.modified())
}

/// Opens whatever right-click menu is drawn at `at` (window coordinates), as a right-click there would: the element's
/// own right-press handling runs, then its menu opens. Deferred past the key event that asked for it.
pub fn right_click_at(at: gpui_kit::Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut App) {
    use gpui_kit::{Modifiers, MouseDownEvent, MouseUpEvent, PlatformInput};
    window.defer(cx, move |window, cx| {
        let (button, modifiers) = (MouseButton::Right, Modifiers::default());
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers, click_count: 1, first_mouse: false }),
            cx,
        );
        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers, click_count: 1 }), cx);
    });
}

/// Where the keyboard opens an element's right-click menu: this far in from its left or right edge, at mid-height.
/// Pick a spot no inner control answers a right-click on (a row's blank end, not its text field).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuPoint {
    FromLeft(f32),
    FromRight(f32),
}

impl MenuPoint {
    fn at(self, b: gpui_kit::Bounds<gpui_kit::Pixels>) -> gpui_kit::Point<gpui_kit::Pixels> {
        let x = match self {
            MenuPoint::FromLeft(d) => b.left() + gpui_kit::px(d),
            MenuPoint::FromRight(d) => b.right() - gpui_kit::px(d),
        };
        gpui_kit::point(x, b.center().y)
    }
}

/// The keyboard trigger for an element's right-click menu (Kit's `context_menu` opens on a right press only).
///
/// # Use when
/// Anything with a right-click menu that the keyboard can reach: the element itself takes focus, or a control inside
/// it does.
/// # Example
/// ```ignore
/// div().id("row").menu_keys(MenuPoint::FromRight(20.)).context_menu(…)
/// ```
pub trait MenuKeys: InteractiveElement + ParentElement + Sized {
    /// Shift+F10 or the Menu key, while this element or anything inside it has the keyboard, opens its right-click
    /// menu as a right-click at `at` would.
    fn menu_keys(self, at: MenuPoint) -> Self {
        use gpui_kit::base::ElementExt as _;
        let bounds = Rc::new(std::cell::Cell::new(None));
        let seen = bounds.clone();
        self.on_prepaint(move |b, _, _| seen.set(Some(b))).on_key_down(move |event, window, cx| {
            if !is_menu_key(&event.keystroke) {
                return;
            }
            let Some(b) = bounds.get() else { return };
            cx.stop_propagation();
            right_click_at(at.at(b), window, cx);
        })
    }
}

impl<T: InteractiveElement + ParentElement + Sized> MenuKeys for T {}

/// A button that opens a menu. Its label shows the current choice ("Dev · Offline").
///
/// # Use when
/// A setting with a few named choices, or a group of related actions ("⋯").
/// # Don't use when
/// The control runs an action directly: use `Button`, or `SplitButton` when it also has modes.
#[derive(IntoElement)]
pub struct MenuButton {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    ghost: bool,
    caret: bool,
    size: ControlSize,
    aria: Option<SharedString>,
    tab_stop: bool,
    disabled: Option<SharedString>,
    entries: Rc<Vec<MenuEntry>>,
}

impl MenuButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, entries: Vec<MenuEntry>) -> Self {
        MenuButton {
            id: id.into(),
            label: label.into(),
            icon: None,
            ghost: true,
            caret: true,
            size: ControlSize::Default,
            aria: None,
            tab_stop: false,
            disabled: None,
            entries: Rc::new(entries),
        }
    }

    /// An icon-only menu ("⋯"); the label becomes the tooltip.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A menu-bar menu (File, Edit…): no caret.
    pub fn plain(mut self) -> Self {
        self.caret = false;
        self
    }

    pub fn outlined(mut self) -> Self {
        self.ghost = false;
        self
    }

    /// Tab reaches a ghost menu too: one whose commands have no shortcut or palette entry of their own. An outlined
    /// menu always has a Tab stop.
    pub fn tab_stop(mut self) -> Self {
        self.tab_stop = true;
        self
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    /// The choice can't change now. Hovering says why: the label is cut short and nothing else on screen explains it.
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    /// The name assistive technology reads, when the visible label ("3 more ›") doesn't say enough.
    pub fn accessible_name(mut self, name: impl Into<SharedString>) -> Self {
        self.aria = Some(name.into());
        self
    }
}

impl RenderOnce for MenuButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let entries = self.entries.clone();
        let id = self.id.clone();
        let mut trigger = ChromeButton::new(self.id).with_size(kit_size(self.size));
        trigger = if self.ghost { trigger.ghost() } else { trigger.outline() };
        trigger = match self.icon {
            Some(icon) => trigger.icon(icon.view()).accessibility_label(self.label.clone()).tooltip(self.label),
            None => {
                let shown = trigger.label(self.label).dropdown_caret(self.caret);
                match self.aria {
                    Some(name) => shown.accessibility_label(name),
                    None => shown,
                }
            }
        };
        if let Some(reason) = self.disabled {
            return gpui_kit::div()
                .id((id, "why"))
                .tooltip(move |window, cx| crate::tooltip::view(reason.clone(), window, cx))
                .child(trigger.disabled(true))
                .into_any_element();
        }
        // The button's click handler toggles the menu, so it advertises Click and UI Automation gets Invoke (GPUI answers
        // it with a press at the button's centre). An outlined menu is a field of the form (a choice shown as its
        // value), so Tab reaches it; a ghost one (the menu bar, a pane's "⋯") stays out of the window's reading order
        // (AP-WIN-04). Kit draws ghost and outline buttons with the arrow; every Titanium button shows the hand.
        let field = !self.ghost || self.tab_stop;
        Dropdown::new(id, entries, move |toggle| {
            trigger.cursor_pointer().on_click(move |_, window, cx| toggle(window, cx)).tab_stop(field).into_any_element()
        })
        .into_any_element()
    }
}

/// The title bar's menus (File, Edit…). One is open at a time, and while one is open, pointing at another opens that
/// one instead, as in any Windows menu bar. Clicking the open menu's name closes it.
///
/// # Use when
/// The window's top-level menus, and only there.
/// # Don't use when
/// A single menu anywhere else: use `MenuButton`.
#[derive(IntoElement)]
pub struct MenuBar {
    id: ElementId,
    menus: Vec<(SharedString, Rc<Vec<MenuEntry>>)>,
    state: Option<Entity<MenuBarState>>,
}

impl MenuBar {
    pub fn new(id: impl Into<ElementId>) -> Self {
        MenuBar { id: id.into(), menus: Vec::new(), state: None }
    }

    /// State the app owns, so its shortcuts (Alt+F, F10) can open a menu with [`MenuBarState::open`].
    pub fn state(mut self, state: &Entity<MenuBarState>) -> Self {
        self.state = Some(state.clone());
        self
    }

    pub fn menu(mut self, label: impl Into<SharedString>, entries: Vec<MenuEntry>) -> Self {
        self.menus.push((label.into(), Rc::new(entries)));
        self
    }
}

/// Which menu is open, and its popup, kept across frames for the bar.
#[derive(Default)]
pub struct MenuBarState {
    open: Option<usize>,
    /// How many menus the bar drew last, for Left/Right to wrap around.
    count: usize,
    popup: Option<Entity<MenuView>>,
    /// What had focus before the first menu opened; it gets focus back when the bar closes.
    return_focus: Option<FocusHandle>,
    /// Where the bar was drawn: a menu drops below it and gets the room under it.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    _dismissed: Option<Subscription>,
}

impl MenuBarState {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| MenuBarState::default())
    }

    /// Opens the menu at `index` (0 is the first), as Alt+<its letter> or F10 would.
    pub fn open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.count {
            self.show(Some(index), window, cx);
        }
    }

    /// Closes the open menu, if any (for when what it shows has gone stale).
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(None, window, cx);
    }

    /// Left/Right while a menu is open: the neighbouring menu, wrapping at the ends.
    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open else { return };
        if self.count == 0 {
            return;
        }
        let next = if forward { (open + 1) % self.count } else { (open + self.count - 1) % self.count };
        self.show(Some(next), window, cx);
    }

    fn show(&mut self, menu: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.open == menu {
            return;
        }
        if self.open.is_none() {
            self.return_focus = window.focused(cx);
        }
        // Switching menus drops the old popup; its replacement is built (and focused) when the bar next draws.
        self.open = menu;
        self.popup = None;
        self._dismissed = None;
        if menu.is_none()
            && let Some(focus) = self.return_focus.take()
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}

impl RenderOnce for MenuBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state.clone().unwrap_or_else(|| window.use_keyed_state(self.id.clone(), cx, |_, _| MenuBarState::default()));
        let count = self.menus.len();
        if state.read(cx).count != count {
            state.update(cx, |s, _| s.count = count);
        }
        let open = state.read(cx).open;
        // An open popup passes Left and Right on when it has no submenu to enter or leave: they move along the bar.
        let mut bar = div()
            .id(self.id)
            .role(Role::MenuBar)
            .flex()
            .items_center()
            .gap(gpui_kit::px(1.))
            .on_action({
                let state = state.clone();
                move |_: &SelectLeft, window, cx| state.update(cx, |s, cx| s.step(false, window, cx))
            })
            .on_action({
                let state = state.clone();
                move |_: &SelectRight, window, cx| state.update(cx, |s, cx| s.step(true, window, cx))
            })
            .on_prepaint({
                let bounds = state.read(cx).bounds.clone();
                move |drawn, _, _| bounds.set(drawn)
            });
        for (ix, (label, entries)) in self.menus.into_iter().enumerate() {
            let trigger = ChromeButton::new(SharedString::from(format!("menu-{}", label.to_lowercase())))
                .ghost()
                .with_size(Size::Small)
                .label(label)
                .selected(open == Some(ix))
                .on_mouse_down(MouseButton::Left, {
                    let state = state.clone();
                    move |_, window, cx| {
                        // The title bar would otherwise start dragging the window.
                        window.prevent_default();
                        cx.stop_propagation();
                        state.update(cx, |s, cx| {
                            let next = if s.open == Some(ix) { None } else { Some(ix) };
                            s.show(next, window, cx);
                        });
                    }
                })
                .on_click({
                    // The mouse is handled on press, above; this is Enter or Space on a focused menu name.
                    let state = state.clone();
                    move |event: &ClickEvent, window, cx| {
                        if matches!(event, ClickEvent::Keyboard(_)) {
                            state.update(cx, |s, cx| {
                                let next = if s.open == Some(ix) { None } else { Some(ix) };
                                s.show(next, window, cx);
                            });
                        }
                    }
                });
            let mut item = div()
                .id(("menu-bar-item", ix))
                .relative()
                .child(trigger)
                .on_hover({
                    let state = state.clone();
                    move |hovered, window, cx| {
                        if *hovered {
                            state.update(cx, |s, cx| {
                                if s.open.is_some() {
                                    s.show(Some(ix), window, cx);
                                }
                            });
                        }
                    }
                });
            if open == Some(ix) {
                let popup = popup_for(&state, ix, &entries, window, cx);
                item = item.child(deferred(
                    anchored()
                        .anchor(Anchor::TopLeft)
                        .snap_to_window_with_margin(gpui_kit::px(8.))
                        .child(div().occlude().top_1().child(popup)),
                ));
            }
            bar = bar.child(item);
        }
        bar
    }
}

/// The open menu's popup: built and focused the first time it draws, then kept until it closes.
fn popup_for(
    state: &Entity<MenuBarState>,
    ix: usize,
    entries: &Rc<Vec<MenuEntry>>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<MenuView> {
    if let Some(popup) = state.read(cx).popup.clone() {
        return popup;
    }
    // Shortcuts resolve against what had focus before the bar opened, also when this menu opened from another.
    let context = state.read(cx).return_focus.clone();
    let popup = MenuView::open(entries.clone(), context, None, window, cx);
    // A long menu scrolls in the room below the bar rather than sliding up over it.
    let bar = state.read(cx).bounds.clone();
    popup.update(cx, |menu, _| menu.hang_under(bar));
    // Escape, a click outside or a chosen item dismisses the popup. The bar settles after the event: a press on a
    // menu name dismisses the popup too, and that press has already switched or closed the bar itself.
    let dismissed = window.subscribe(&popup, cx, {
        let state = state.downgrade();
        move |_, _: &DismissEvent, window, cx| {
            let state = state.clone();
            window.defer(cx, move |window, cx| {
                _ = state.update(cx, |s, cx| {
                    if s.open != Some(ix) {
                        return;
                    }
                    s.open = None;
                    s.popup = None;
                    s._dismissed = None;
                    // The popup hands focus back itself unless an item moved it on (a dialog); this covers a popup
                    // that opened from another menu, whose earlier focus is gone.
                    let return_focus = s.return_focus.take();
                    if window.focused(cx).is_none()
                        && let Some(focus) = return_focus
                    {
                        focus.focus(window, cx);
                    }
                    cx.notify();
                });
            });
        }
    });
    state.update(cx, |s, _| {
        s.popup = Some(popup.clone());
        s._dismissed = Some(dismissed);
    });
    popup
}

/// An action with modes: the main half runs the current mode, the caret opens the mode menu.
/// While busy, the main half swaps to its cancel verb and the caret hides (BB-BUILD: "Cancel build").
#[derive(IntoElement)]
pub struct SplitButton {
    main: Button,
    menu_id: ElementId,
    menu_label: SharedString,
    entries: Rc<Vec<MenuEntry>>,
    show_menu: bool,
    tab_stop: bool,
    kind: ButtonKind,
}

impl SplitButton {
    /// `main` is the action button (its kind decides the menu half's look).
    pub fn new(main: Button, menu_id: impl Into<ElementId>, menu_label: impl Into<SharedString>, entries: Vec<MenuEntry>) -> Self {
        // Beside an action that can't run, the caret is still live: neutral, so it doesn't read as the action.
        let kind = if main.is_disabled() { ButtonKind::Secondary } else { main.current_kind() };
        SplitButton {
            main,
            menu_id: menu_id.into(),
            menu_label: menu_label.into(),
            entries: Rc::new(entries),
            show_menu: true,
            tab_stop: false,
            kind,
        }
    }

    /// Tab reaches the caret after the action. Alt+Down on the action opens the menu either way.
    pub fn tab_stop(mut self) -> Self {
        self.tab_stop = true;
        self
    }

    /// Hide the mode caret (while a build runs).
    pub fn hide_menu(mut self, hide: bool) -> Self {
        self.show_menu = !hide;
        self
    }
}

impl RenderOnce for SplitButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let entries = self.entries.clone();
        let menu_id = self.menu_id.clone();
        let mut caret = ChromeButton::new(self.menu_id)
            .icon(Icon::ChevronDown.view())
            .accessibility_label(self.menu_label.clone())
            .tooltip(self.menu_label);
        caret = match self.kind {
            ButtonKind::Primary => caret.primary(),
            ButtonKind::Danger => caret.danger(),
            ButtonKind::Secondary => caret.outline(),
            ButtonKind::Ghost | ButtonKind::Link => caret.ghost(),
        };
        let row = div().flex().flex_1().min_w_0().items_center().gap(gpui_kit::px(1.)).child(self.main);
        if self.show_menu {
            let stop = self.tab_stop;
            let open: Rc<std::cell::RefCell<Option<MenuHandler>>> = Rc::default();
            let by_key = open.clone();
            row.on_key_down(move |event, window, cx| {
                let k = &event.keystroke;
                if k.key == "down" && k.modifiers.alt && !k.modifiers.control && !k.modifiers.shift {
                    let toggle = by_key.borrow().clone();
                    if let Some(toggle) = toggle {
                        cx.stop_propagation();
                        toggle(window, cx);
                    }
                }
            })
            .child(div().flex_none().child(Dropdown::new(menu_id, entries, move |toggle| {
                *open.borrow_mut() = Some(toggle.clone());
                caret.cursor_pointer().on_click(move |_, window, cx| toggle(window, cx)).tab_stop(stop).into_any_element()
            })))
        } else {
            row
        }
    }
}

fn kit_size(size: ControlSize) -> Size {
    match size {
        ControlSize::Compact => Size::Small,
        ControlSize::Default => Size::Medium,
        ControlSize::Large => Size::Large,
    }
}

/// Shortcuts for the gallery's menu, so its lines show real bindings as an app's do.
mod story_actions {
    gpui_kit::actions!(titanium_float_story, [Duplicate, Rename]);
}

/// The floating plane at rest: a menu, a drop-down card, tooltips and a dialog's sheet, drawn in place so a sweep
/// shows them without any input.
pub fn stories() -> crate::story::Stories {
    use crate::story::Story;
    use gpui_kit::px;

    /// Room round a surface for its shadow to fall into.
    fn stage(child: impl IntoElement) -> AnyElement {
        div().p(px(32.)).pb(px(56.)).flex().items_start().gap(px(32.)).child(child).into_any_element()
    }

    vec![
        Story {
            name: "float/menu",
            render: |window, cx| {
                let menu = window.use_keyed_state("float-menu", cx, |window, cx| {
                    cx.bind_keys([
                        gpui_kit::KeyBinding::new("ctrl-d", story_actions::Duplicate, None),
                        gpui_kit::KeyBinding::new("f2", story_actions::Rename, None),
                    ]);
                    let entries = vec![
                        MenuEntry::Header("Asset".into()),
                        MenuEntry::item("Duplicate", |_, _| {}).keys(Some(Box::new(story_actions::Duplicate))),
                        MenuEntry::item("Rename", |_, _| {}).keys(Some(Box::new(story_actions::Rename))),
                        MenuEntry::item("Show in Explorer", |_, _| {}).checked(true),
                        MenuEntry::item("Publish…", |_, _| {}).disabled(Some("Fix 1 blocker first")),
                        MenuEntry::Separator,
                        MenuEntry::submenu("Convert to", vec![MenuEntry::item("xmodel", |_, _| {})]),
                        MenuEntry::item("Copy name", |_, _| {}).detail("ar_standard_mp"),
                    ];
                    MenuView::new(Rc::new(entries), None, window, cx).highlighted(2)
                });
                stage(menu)
            },
        },
        Story {
            name: "float/popover",
            render: |_, cx| {
                use crate::props::popup;
                let p = crate::theme::Theme::get(cx).palette;
                let names = ["t7_ar_standard", "t7_ar_accurate", "t7_smg_standard", "t7_shotgun_pump", "t7_sniper_powerbolt"];
                let mut rows = Vec::new();
                for (i, name) in names.iter().enumerate() {
                    let mut row = div()
                        .id(("float-row", i))
                        .h(px(popup::LINE))
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .rounded(popup::row_radius())
                        .font_family(crate::tokens::Text::MonoSmall.family())
                        .text_size(px(crate::tokens::Text::MonoSmall.size_px()))
                        .text_color(p.fg.hsla())
                        .child(*name);
                    // The second line is the keyboard's highlight, the fourth the current value.
                    if i == 1 {
                        row = row.bg(p.hover.hsla());
                    } else if i == 3 {
                        row = row.bg(p.accent.with_alpha(0.15).hsla());
                    }
                    rows.push(row.into_any_element());
                }
                let len = rows.len();
                stage(popup::card(cx).w(px(260.)).child(popup::window(rows, 0., len)))
            },
        },
        Story {
            name: "float/tooltip",
            render: |_, cx| {
                div()
                    .p(px(32.))
                    .pb(px(48.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(24.))
                    .child(crate::tooltip::preview("Close", cx))
                    .child(crate::tooltip::preview("Fix 1 blocker first: the zone has no name.", cx))
                    .into_any_element()
            },
        },
        Story {
            name: "float/dialog",
            render: |window, cx| {
                use crate::dialog::{DialogSpec, Field, Verb};
                let input = window.use_keyed_state("float-dialog-name", cx, |window, cx| {
                    crate::field::TextInput::new(window, cx).default_value("ar standard")
                });
                let body = Field::new("Name", crate::field::TextField::new(&input)).error(Some("Names can't contain spaces."));
                let spec = DialogSpec::new("Rename asset", body, Verb::new("Rename"), |_, _| {})
                    .subtitle("weapon · ar_standard_mp")
                    .blocked(Some("Fix the name first".into()));
                stage(crate::dialog::preview(spec, cx))
            },
        },
    ]
}
