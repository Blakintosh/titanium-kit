//! `FlyoutButton`: a small toolbar button that opens a panel of your own content under it (Apex's Explorer filters).

use std::rc::Rc;

use gpui_kit::component::button::{Button as KitButton, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::{AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div, px};

use crate::icon::Icon;
use crate::theme::{Fg, Theme};
use crate::tokens::Radius;

pub(crate) type Content = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// An icon button (or a short label) that opens a panel under it, aligned to its right edge. Clicking outside or
/// pressing Esc closes the panel.
///
/// # Use when
/// A toolbar control needs more than a menu of items: pills, a search box, a long list of choices.
/// # Don't use when
/// The choices are a plain list of actions: use a `MenuButton`.
/// # Example
/// ```ignore
/// FlyoutButton::new("filters", "Filters").icon(Icon::Filter).active(any).width(280.).content(|window, cx| …)
/// ```
#[derive(IntoElement)]
pub struct FlyoutButton {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    active: bool,
    width: f32,
    tooltip: Option<SharedString>,
    content: Option<Content>,
}

impl FlyoutButton {
    /// `label` is the button's text, or its accessible name and tooltip when it has an icon.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        FlyoutButton { id: id.into(), label: label.into(), icon: None, active: false, width: 280., tooltip: None, content: None }
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Lit while what the panel sets is in use (a filter is on).
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// The panel's width in px.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
    /// What the panel holds. Built again each time the panel draws, so it can follow the app's state.
    pub fn content(mut self, content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.content = Some(Rc::new(content));
        self
    }
}

impl RenderOnce for FlyoutButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = &Theme::get(cx).palette;
        let rest = Theme::hsla(p.base.with_alpha(0.));
        let variant = ButtonCustomVariant::new(cx)
            .color(rest)
            .foreground(Theme::hsla(p.fg(if self.active { Fg::Default } else { Fg::Muted })))
            .hover(Theme::hsla(p.hover))
            .active(Theme::hsla(p.hover));
        let mut button = KitButton::new(self.id.clone()).custom(variant).with_size(Size::Small).rounded(Radius::Sm.px());
        if self.active {
            button = button.bg(Theme::hsla(p.accent.with_alpha(0.2)));
        }
        button = match self.icon {
            Some(icon) => button.icon(icon.kit()).accessibility_label(self.label.clone()),
            None => button.label(self.label.clone()),
        };
        button = button.tooltip(self.tooltip.clone().unwrap_or_else(|| self.label.clone()));
        let Some(content) = self.content else { return button.into_any_element() };
        // The popover opens on a mouse press; the empty click handler lets UI Automation Invoke it (see MenuButton).
        let trigger = button.on_click(|_, _, _| {}).tab_stop(false);
        panel(SharedString::from(format!("{:?}-flyout", self.id)), trigger, self.width, 8., content, cx).into_any_element()
    }
}

/// A trigger with a panel of content under it, aligned to its right edge: base's `Popover` owns the open state,
/// dismissal, focus and placement; this is its surface (the overlay fill, the popup ring and shadow, 12 px in).
/// `gap` is the space between the content's children.
/// The trigger is told when the panel is open, so a button shows itself pressed while its panel is up.
pub(crate) fn panel<T: gpui_kit::base::Selectable + IntoElement + 'static>(
    id: SharedString,
    trigger: T,
    width: f32,
    gap: f32,
    content: Content,
    cx: &App,
) -> gpui_kit::base::Popover {
    let p = Theme::get(cx).palette;
    let (surface, fg, ring) = (Theme::hsla(p.overlay), Theme::hsla(p.fg), Theme::hsla(p.fg).alpha(0.1));
    gpui_kit::base::Popover::new(id)
        .anchor(gpui_kit::Anchor::TopRight)
        .offset(px(4.))
        .trigger(trigger)
        .content(move |_, window, cx| {
            let body = crate::tokens::motion::enter("flyout-enter", div().w(px(width)).flex().flex_col().gap(px(gap)).child(content(window, cx)));
            div()
                .id("content")
                .occlude()
                .tab_group()
                .flex()
                .flex_col()
                .bg(surface)
                .text_color(fg)
                .shadow(crate::menu_view::surface_shadow(ring))
                .rounded(px(6.))
                .p_3()
                .child(body)
        })
}

