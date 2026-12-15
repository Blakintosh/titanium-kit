//! Title-bar pieces: `UpdateChip` (a chip that opens a flyout), `ToolButton` (a launcher with the program's own
//! icon and a right-click menu), `SearchTrigger` (a button dressed as a search field that opens a palette) and
//! `DropOverlay` (an overlay that takes dropped files).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::chrome_button::{ChromeButton, Size};
use crate::menu_view::ContextMenuExt as _;
use crate::menu::MenuKeys as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, ExternalPaths, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt, Window, div, img, px,
};

use crate::focus::FocusRing as _;
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::theme::{Intent, Theme};
use crate::tokens::{ControlSize, Radius, Space, Text, Width};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type OpenHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type ContentBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type DropHandler = Rc<dyn Fn(Vec<PathBuf>, &mut Window, &mut App)>;

/// A small title-bar chip ("↓ Update ready") that opens a flyout of details and actions. Its open state is the
/// app's, so a menu entry can open it and closing it can be reported back.
///
/// # Use when
/// A live state in the title bar the user can act on: an update, a component update.
/// # Don't use when
/// The control runs one action: use `Button`. It lists choices: use `MenuButton`.
/// # Example
/// ```ignore
/// UpdateChip::new("update", "Update ready").glyph(Icon::Download, Intent::Accent).open(open)
///     .on_open_change(|open, _, cx| …).content(|_, _| text(Text::Body, "…").into_any_element())
/// ```
#[derive(IntoElement)]
pub struct UpdateChip {
    id: ElementId,
    label: SharedString,
    tooltip: Option<SharedString>,
    glyph: Option<(Icon, Option<Intent>)>,
    open: bool,
    on_open_change: Option<OpenHandler>,
    on_click: Option<Handler>,
    content: Option<ContentBuilder>,
    flyout_width: f32,
}

impl UpdateChip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        UpdateChip {
            id: id.into(),
            label: label.into(),
            tooltip: None,
            glyph: None,
            open: false,
            on_open_change: None,
            on_click: None,
            content: None,
            flyout_width: 340.,
        }
    }
    /// The flyout's width in px (340 unless an app says otherwise).
    pub fn flyout_width(mut self, width: f32) -> Self {
        self.flyout_width = width;
        self
    }
    /// The leading glyph, coloured by its intent (None = muted).
    pub fn glyph(mut self, icon: Icon, intent: Option<Intent>) -> Self {
        self.glyph = Some((icon, intent));
        self
    }
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn on_open_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }
    /// A chip without a flyout runs this instead (the Setup Doctor chip).
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
    /// The flyout, rebuilt on every render so it follows the app's state.
    pub fn content(mut self, content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.content = Some(Rc::new(content));
        self
    }
}

impl RenderOnce for UpdateChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let mut trigger = ChromeButton::new(self.id.clone()).ghost().with_size(Size::Small).label(self.label.clone());
        if let Some((icon, intent)) = self.glyph {
            let color = intent.map_or(p.muted, |i| p.intent(i));
            trigger = trigger.icon(icon.view().text_color(color.hsla()));
        }
        if let Some(tip) = self.tooltip {
            trigger = trigger.tooltip(tip);
        }
        let Some(content) = self.content else {
            match self.on_click {
                Some(click) => trigger = trigger.cursor_pointer().on_click(move |_, window, cx| click(window, cx)),
                // A chip with nothing to do ("No changes") is a status, not a button: disabled, so assistive
                // technology reads it as unavailable instead of offering an Invoke that does nothing.
                None => trigger = trigger.disabled(true),
            }
            return trigger.into_any_element();
        };
        let width = self.flyout_width;
        trigger = trigger.cursor_pointer();
        // Opens on a mouse press; the empty click handler lets UI Automation Invoke it (see MenuButton).
        let trigger = trigger.on_click(|_, _, _| {}).tab_stop(false);
        let mut popover = crate::flyout::panel(SharedString::from(format!("{:?}-flyout", self.id)), trigger, width, 12., content, cx).open(self.open);
        if let Some(change) = self.on_open_change {
            popover = popover.on_open_change(move |open, window, cx| change(*open, window, cx));
        }
        popover.into_any_element()
    }
}

/// A launcher in the toolbar: the program's own icon (a cached PNG) or a fallback glyph, its name as the tooltip,
/// and an optional right-click menu.
///
/// # Use when
/// Starting an external program (Asset Editor, Radiant, a pinned tool).
/// # Don't use when
/// The action is the app's own: use `Button` or `IconButton`.
/// # Example
/// ```ignore
/// ToolButton::new("radiant", "Radiant").image(Some(png)).tooltip("Radiant (Ctrl+Shift+R)").on_click(|_, cx| …)
/// ```
#[derive(IntoElement)]
pub struct ToolButton {
    id: ElementId,
    label: SharedString,
    tooltip: Option<SharedString>,
    image: Option<PathBuf>,
    icon: Option<Icon>,
    text_fallback: bool,
    show_label: bool,
    checked: Option<bool>,
    fallback: Icon,
    disabled: Option<SharedString>,
    on_click: Option<Handler>,
    menu: Vec<MenuEntry>,
}

impl ToolButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        ToolButton {
            id: id.into(),
            label: label.into(),
            tooltip: None,
            image: None,
            icon: None,
            text_fallback: false,
            show_label: false,
            checked: None,
            fallback: Icon::AppWindow,
            disabled: None,
            on_click: None,
            menu: Vec::new(),
        }
    }
    /// The icon PNG, when it has been extracted.
    pub fn image(mut self, image: Option<PathBuf>) -> Self {
        self.image = image;
        self
    }
    /// An action icon from the kit's set (Save, Undo): drawn when there is no program image, in place of the generic fallback glyph.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    /// With neither an image nor an `icon`, show the label as text instead of the generic fallback glyph. The button widens to fit it.
    pub fn text_fallback(mut self) -> Self {
        self.text_fallback = true;
        self
    }
    /// Makes the button a toggle command that is on (`true`) or off: on, it is filled with the accent tint (as a selected row is) and
    /// announces itself as checked. Left unset, the button is an ordinary one.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
    /// Keep the program name beside its image or fallback icon in a roomy toolbar.
    pub fn show_label(mut self, show: bool) -> Self {
        self.show_label = show;
        self
    }
    pub fn fallback(mut self, icon: Icon) -> Self {
        self.fallback = icon;
        self
    }
    /// The tooltip; the label is used when there is none.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
    /// The right-click menu.
    pub fn menu(mut self, entries: Vec<MenuEntry>) -> Self {
        self.menu = entries;
        self
    }
}

impl RenderOnce for ToolButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = crate::focus::handle(&self.id, self.disabled.is_none(), window, cx);
        let p = Theme::get(cx).palette;
        let text_only = self.image.is_none() && self.icon.is_none() && self.text_fallback;
        let named = self.show_label && !text_only;
        let label = named.then(|| crate::primitives::text(Text::Body, self.label.clone()));
        let glyph = match (&self.image, self.icon) {
            (Some(path), _) => img(path.clone()).size(px(18.)).into_any_element(),
            (None, Some(icon)) => div().text_color(p.muted.hsla()).child(icon.view()).into_any_element(),
            (None, None) if text_only => crate::primitives::text(Text::Caption, self.label.clone()).truncate().into_any_element(),
            (None, None) => div().text_color(p.muted.hsla()).child(self.fallback.view()).into_any_element(),
        };
        let tip = self.disabled.clone().or(self.tooltip.clone()).unwrap_or_else(|| self.label.clone());
        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label)
            .test_support()
            .track_focus(&focus)
            .focus_ring(cx)
                        .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(28.))
            .when(text_only, |el| el.px(px(8.)).max_w(px(120.)))
            .when(named, |el| el.px(Space::S2.px()).gap(Space::S1_5.px()))
            .when(!text_only && !named, |el| el.w(px(28.)))
            .rounded(Radius::Sm.px())
            .when_some(self.checked, |el, on| {
                el.aria_toggled(if on { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                    .when(on, |el| el.bg(p.accent.with_alpha(0.16).hsla()).text_color(p.fg.hsla()))
            })
            .child(glyph)
            .children(label)
            .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx));
        if self.disabled.is_some() {
            el = el.opacity(0.45);
        } else {
            let hover = p.hover.hsla();
            el = el.cursor_pointer();
            if self.checked != Some(true) {
                el = el.hover(move |s| s.bg(hover));
            }
            if let Some(click) = self.on_click {
                let keyboard = click.clone();
                // Enter and Space act on the press; GPUI's keyboard click on their release is dropped, or each key
                // would act twice and a toggle would turn itself back (T-042).
                el = el
                    .on_click(move |event, window, cx| {
                        if !event.is_keyboard() {
                            click(window, cx);
                        }
                    })
                    .on_key_down(move |event, window, cx| {
                        if crate::focus::is_press(event, &["enter", "space"]) {
                            cx.stop_propagation();
                            keyboard(window, cx);
                        }
                    });
            }
        }
        if self.menu.is_empty() {
            return el.into_any_element();
        }
        let entries = Rc::new(self.menu);
        el.menu_keys(crate::menu::MenuPoint::FromLeft(14.))
            .context_menu(entries)
            .into_any_element()
    }
}

/// A button dressed as a search field: a recessed well with a search glyph, a faint placeholder and the shortcut that
/// does the same. Pressing it (a click, Enter or Space) opens the app's real search, a palette, rather than taking
/// typing itself.
///
/// # Use when
/// The title bar's centre ([`crate::shell::TitleBar::center`]) offers "Go to asset…" and the like, opening a palette.
/// # Don't use when
/// Typing should filter the list right there: use `SearchField`. A plain command: use `Button`.
/// # Example
/// ```ignore
/// SearchTrigger::new("go-to", "Go to asset…").shortcut("Ctrl+P").width(Width::FieldMedium).on_click(|window, cx| …)
/// ```
#[derive(IntoElement)]
pub struct SearchTrigger {
    id: ElementId,
    placeholder: SharedString,
    shortcut: Option<SharedString>,
    width: Width,
    on_click: Option<Handler>,
}

impl SearchTrigger {
    /// `placeholder` is the faint text in the well ("Go to asset…") and the button's accessible name.
    pub fn new(id: impl Into<ElementId>, placeholder: impl Into<SharedString>) -> Self {
        SearchTrigger { id: id.into(), placeholder: placeholder.into(), shortcut: None, width: Width::FieldMedium, on_click: None }
    }
    /// The keys that open the same search, shown at the well's end ("Ctrl+P").
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }
    /// The well's width (default `FieldMedium`). It narrows, never widens, when its slot is tighter.
    pub fn width(mut self, width: Width) -> Self {
        self.width = width;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SearchTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = crate::focus::handle(&self.id, true, window, cx);
        let p = Theme::get(cx).palette;
        // The ring wins over the hover edge. GPUI applies a hover style after a focus one, so it is decided here.
        let ring = focus.is_focused(window) && window.last_input_was_keyboard();
        let strong = p.border_strong.hsla();
        let tip = match &self.shortcut {
            Some(keys) => SharedString::from(format!("{} ({keys})", self.placeholder.trim_end_matches('…'))),
            None => self.placeholder.clone(),
        };
        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.placeholder.clone())
            .test_support()
            .track_focus(&focus)
            .flex()
            .flex_shrink(1.)
            .min_w_0()
            .items_center()
            .gap(Space::S1_5.px())
            .w(px(self.width.px()))
            .h(ControlSize::Default.height())
            .pl(Space::S2.px())
            .pr(Space::S1.px())
            .rounded(Radius::Sm.px())
            // A well milled into the bar it sits in: the recessed depth under a quiet rim that firms under the pointer.
            .bg(p.sunken.hsla())
            .shadow(crate::elevation::recessed(cx))
            .border_1()
            .border_color(if ring { p.accent.hsla() } else { crate::elevation::pane_rim(cx) })
            .when(!ring, |el| el.hover(move |s| s.border_color(strong)))
            .cursor_pointer()
            .tooltip(move |window, cx| crate::tooltip::view(tip.clone(), window, cx))
            .child(div().flex_none().text_color(p.subtle.hsla()).child(Icon::Search.small()))
            .child(div().flex_1().min_w_0().child(crate::primitives::text(Text::Body, self.placeholder).fg(crate::theme::Fg::Subtle).truncate()))
            .children(self.shortcut.map(crate::controls::Kbd::chord));
        if let Some(click) = self.on_click {
            let keyboard = click.clone();
            el = el.on_click(move |_, window, cx| click(window, cx)).on_key_down(move |event, window, cx| {
                if crate::focus::is_press(event, &["enter", "space"]) {
                    cx.stop_propagation();
                    keyboard(window, cx);
                }
            });
        }
        el
    }
}

/// Wraps a region that takes dropped files. While a file it accepts is dragged over, an overlay with `message`
/// covers the region; dropping hands the accepted paths to the app.
///
/// # Use when
/// A region takes files from Explorer (pin an `.exe` on the title bar, the Export2Rust queue).
/// # Don't use when
/// Reordering items inside the app.
/// # Example
/// ```ignore
/// DropOverlay::new("pin-drop", "Drop to pin this program to the title bar", title_bar)
///     .accept(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))).on_drop(|paths, _, cx| …)
/// ```
#[derive(IntoElement)]
pub struct DropOverlay {
    id: ElementId,
    message: SharedString,
    child: AnyElement,
    accept: Rc<dyn Fn(&Path) -> bool>,
    on_drop: Option<DropHandler>,
}

impl DropOverlay {
    pub fn new(id: impl Into<ElementId>, message: impl Into<SharedString>, child: impl IntoElement) -> Self {
        DropOverlay { id: id.into(), message: message.into(), child: child.into_any_element(), accept: Rc::new(|_| true), on_drop: None }
    }
    /// Which files the zone takes.
    pub fn accept(mut self, accept: impl Fn(&Path) -> bool + 'static) -> Self {
        self.accept = Rc::new(accept);
        self
    }
    pub fn on_drop(mut self, handler: impl Fn(Vec<PathBuf>, &mut Window, &mut App) + 'static) -> Self {
        self.on_drop = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for DropOverlay {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let accept = self.accept.clone();
        let accept_drop = self.accept;
        let on_drop = self.on_drop;
        // Invisible until an accepted file is over it. It doesn't occlude, so the controls under it keep working
        // and the title bar still drags the window.
        let overlay = div()
            .id(self.id)
            .test_support()
            .absolute()
            .top(px(2.))
            .bottom(px(2.))
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .rounded(Radius::Md.px())
            .border_1()
            .border_color(p.accent.hsla())
            .bg(p.overlay.hsla())
            .text_size(px(crate::tokens::Text::Caption.size_px()))
            .text_color(p.fg.hsla())
            .opacity(0.)
            .child(div().text_color(p.accent.hsla()).child(Icon::Plus.small()))
            .child(self.message)
            .drag_over::<ExternalPaths>(move |style, paths, _, _| {
                if paths.paths().iter().any(|path| accept(path)) { style.opacity(1.) } else { style }
            })
            .on_drop(move |paths: &ExternalPaths, window, cx| {
                let taken: Vec<PathBuf> = paths.paths().iter().filter(|path| accept_drop(path)).cloned().collect();
                if !taken.is_empty()
                    && let Some(handler) = &on_drop
                {
                    handler(taken, window, cx);
                }
            });
        div().relative().flex_none().w_full().child(self.child).child(overlay)
    }
}

/// Stories for the chips, tool buttons, the search trigger and the drop overlay.
pub fn stories() -> crate::story::Stories {
    use crate::primitives::{hstack, text};
    use crate::story::Story;
    use crate::tokens::{Space, Text};

    vec![
        Story {
            name: "update-chip/states",
            render: |_, _| {
                hstack()
                    .gap(Space::S2)
                    .child(UpdateChip::new("ready", "Update ready").glyph(Icon::Download, Some(Intent::Accent)).content(|_, _| {
                        text(Text::Body, "Blackbird 1.3.0 is ready").into_any_element()
                    }))
                    .child(UpdateChip::new("downloading", "Downloading…").glyph(Icon::Download, None).content(|_, _| {
                        text(Text::Body, "Downloading Blackbird 1.3.0…").into_any_element()
                    }))
                    .child(UpdateChip::new("failed", "Update failed").glyph(Icon::Warning, Some(Intent::Caution)).content(|_, _| {
                        text(Text::Body, "Couldn't download the update").into_any_element()
                    }))
                    .child(UpdateChip::new("doctor", "Setup Doctor").glyph(Icon::Warning, Some(Intent::Caution)))
                    .into_any_element()
            },
        },
        Story {
            name: "tool-button/all",
            render: |_, _| {
                hstack()
                    .gap(Space::S1)
                    .child(ToolButton::new("ape", "Asset Editor").tooltip("Asset Editor (Ctrl+Shift+A)"))
                    .child(ToolButton::new("radiant", "Radiant").fallback(Icon::Sun).show_label(true))
                    .child(ToolButton::new("save", "Save").icon(Icon::Save).tooltip("Save (Ctrl+S)"))
                    .child(ToolButton::new("text", "Rebuild").text_fallback())
                    .child(ToolButton::new("lock-on", "Lock view").icon(Icon::Lock).checked(true))
                    .child(ToolButton::new("lock-off", "Lock view").icon(Icon::Unlock).checked(false))
                    .child(ToolButton::new("copy", "Copy").icon(Icon::Copy))
                    .child(ToolButton::new("cut", "Cut").icon(Icon::Cut))
                    .child(ToolButton::new("paste", "Paste").icon(Icon::Paste))
                    .child(ToolButton::new("missing", "Radiant").disabled("Radiant wasn't found. Open Setup Doctor from the title bar."))
                    .child(ToolButton::new("pinned", "Notepad++").menu(vec![MenuEntry::item("Rename…", |_, _| {}), MenuEntry::Separator, MenuEntry::item("Remove", |_, _| {})]))
                    .into_any_element()
            },
        },
        Story {
            name: "banner/tones",
            render: |_, _| {
                crate::primitives::vstack()
                    .gap(Space::S2)
                    .child(crate::lists::Banner::new("on", Intent::Positive, Icon::CircleCheck, "Use directly is on").message("Stock assets link by name."))
                    .child(
                        crate::lists::Banner::new("off", Intent::Caution, Icon::Warning, "Use directly is off")
                            .message("Dragon isn't installed, so only the stock linker is available."),
                    )
                    .child(hstack().gap(Space::S2).child(crate::lists::Glyph::new(Icon::CircleCheck, Some(Intent::Positive), "")).child(crate::lists::Glyph::new(Icon::Warning, Some(Intent::Caution), "")).child(crate::lists::Glyph::new(Icon::CircleDashed, None, "")))
                    .into_any_element()
            },
        },
        Story {
            name: "search-trigger/widths",
            render: |_, _| {
                crate::primitives::vstack()
                    .gap(Space::S3)
                    .child(SearchTrigger::new("search-short", "Search\u{2026}").width(Width::FieldShort))
                    .child(SearchTrigger::new("search-medium", "Go to asset\u{2026}").shortcut("Ctrl+P"))
                    .child(SearchTrigger::new("search-wide", "Search commands and assets\u{2026}").shortcut("Ctrl+Shift+P").width(Width::Picker380))
                    .into_any_element()
            },
        },
        Story {
            name: "drop-zone/idle",
            render: |_, _| {
                DropOverlay::new("drop", "Drop to pin this program to the title bar", hstack().pad(Space::S2).child(text(Text::Body, "Title bar")))
                    .into_any_element()
            },
        },
    ]
}
