//! `PropertyRow`: one property in the asset editor.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, AnyView, App, ElementId, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, px,
};

use crate::button::IconButton;
use crate::icon::Icon;
use crate::theme::Theme;
use crate::tokens::{ControlSize, Space, Text, Width};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type FocusOf = Rc<dyn Fn(&App) -> FocusHandle>;

/// One property: a state bar on the left edge, the label, the value editor, the old value struck through after a
/// change, a mark slot (⚠ problem, ⊘ disabled) and the row's two actions, ↶ (undo this row's change) and ↑ (use the
/// parent's value). Everything that comes and goes keeps its space, so rows never shift as they change.
///
/// The label's tooltip is the key, its description and its default. A click on the label puts the keyboard in the
/// editor, as a click on a form label does.
///
/// # Use when
/// A property of an asset: the editor's form, a record's fields.
/// # Don't use when
/// A setting in a dialog: use `Field`, which puts the label above.
/// # Example
/// ```ignore
/// PropertyRow::new("damage", "Damage", Width::FieldShort)
///     .tip("damage", "Damage at close range.", "10")
///     .editor(&self.damage)
///     .changed("12")
///     .on_undo(|w, cx| …)
/// ```
#[derive(IntoElement)]
pub struct PropertyRow {
    id: ElementId,
    label: SharedString,
    label_width: Width,
    tip: Option<SharedString>,
    editor: Option<(AnyElement, Option<FocusOf>)>,
    was: Option<SharedString>,
    strike: bool,
    problem: Option<SharedString>,
    disabled: Option<SharedString>,
    selected: bool,
    on_undo: Option<Handler>,
    on_use_parent: Option<Handler>,
    on_select: Option<Handler>,
}

impl PropertyRow {
    /// `label_width` is the label column's width, the same for every row of a form.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, label_width: Width) -> Self {
        PropertyRow {
            id: id.into(),
            label: label.into(),
            label_width,
            tip: None,
            editor: None,
            was: None,
            strike: true,
            problem: None,
            disabled: None,
            selected: false,
            on_undo: None,
            on_use_parent: None,
            on_select: None,
        }
    }

    /// The label's tooltip: the GDT key, what it does, and its default (`(empty)` when that's empty).
    pub fn tip(mut self, key: impl Into<SharedString>, description: impl Into<SharedString>, default: impl Into<SharedString>) -> Self {
        let (key, description, default) = (key.into(), description.into(), default.into());
        let default = if default.is_empty() { SharedString::from("(empty)") } else { default };
        self.tip = Some(if description.is_empty() {
            format!("{key}\n\nDefault: {default}").into()
        } else {
            format!("{key}\n\n{description}\n\nDefault: {default}").into()
        });
        self
    }

    /// The value editor: one of Titanium's editors (a click on the label focuses it).
    pub fn editor<E: Render + Focusable>(mut self, editor: &Entity<E>) -> Self {
        let entity = editor.clone();
        let focus: FocusOf = Rc::new(move |cx| entity.read(cx).focus_handle(cx));
        self.editor = Some((AnyView::from(editor.clone()).into_any_element(), Some(focus)));
        self
    }

    /// A value editor that isn't an entity (a `Checkbox` for a toggle). A click on the label doesn't focus it.
    pub fn editor_element(mut self, editor: impl IntoElement) -> Self {
        self.editor = Some((editor.into_any_element(), None));
        self
    }

    /// The value changed this session: a caution bar, the old value struck through, and ↶ when `on_undo` is set.
    pub fn changed(mut self, was: impl Into<SharedString>) -> Self {
        self.was = Some(was.into());
        self
    }

    /// Don't show the old value (multi-line values, toggles and files, whose editor already says enough).
    pub fn no_strike(mut self) -> Self {
        self.strike = false;
        self
    }

    /// What's wrong with the value: a danger bar and ⚠, with this as its tooltip.
    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    /// The property can't be edited, and why (⊘, with the reason as its tooltip). The editor is disabled by the app
    /// with the same reason.
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// ↶ "Undo change (was X)": shown while the row has a change (see [`Self::changed`]).
    pub fn on_undo(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_undo = Some(Rc::new(handler));
        self
    }

    /// ↑ "Use the parent's value": shown when the row overrides its parent and hasn't changed this session.
    pub fn on_use_parent(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_use_parent = Some(Rc::new(handler));
        self
    }

    /// A press anywhere on the row selects it.
    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for PropertyRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let changed = self.was.is_some();
        let bar = match (&self.problem, changed) {
            (Some(_), _) => Some(p.danger),
            (None, true) => Some(p.caution),
            (None, false) => None,
        };
        let (size, line, _, face) = Text::Body.metrics();

        let focus_editor = self.editor.as_ref().and_then(|(_, f)| f.clone());
        let select = self.on_select.clone();
        let mut label = div()
            .id("label")
            .role(Role::Label)
            .aria_label(self.label.clone())
            .test_support()
            .flex_none()
            .w(px(self.label_width.px()))
            .h_full()
            .flex()
            .items_center()
            .pl(Space::S3.px())
            .pr(Space::S2.px())
            .text_color(if self.disabled.is_some() { p.muted.hsla() } else { p.fg.hsla() })
            .child(div().truncate().child(self.label.clone()))
            .on_click(move |_, window, cx| {
                if let Some(select) = &select {
                    select(window, cx);
                }
                if let Some(focus) = &focus_editor {
                    focus(cx).focus(window, cx);
                }
            });
        if let Some(tip) = self.tip.clone() {
            label = label.tooltip(super::tip(tip));
        }

        let was = self.was.clone().filter(|_| self.strike).map(|was| struck(was, cx));
        let value = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .children(self.editor.map(|(editor, _)| div().flex_1().min_w_0().child(editor)))
            .children(was);

        let mark_slot = mark(self.problem.clone(), self.disabled.clone(), cx);

        let undo = self.on_undo.filter(|_| changed).map(|undo| {
            let was = self.was.clone().unwrap_or_default();
            let was = if was.is_empty() { SharedString::from("(empty)") } else { was };
            IconButton::new("undo", Icon::Undo, format!("Undo change (was {was})"))
                .size(ControlSize::Compact)
                .on_click(move |_, window, cx| undo(window, cx))
        });
        let use_parent = self.on_use_parent.filter(|_| !changed).map(|use_parent| {
            IconButton::new("use-parent", Icon::ArrowUp, "Use the parent's value")
                .size(ControlSize::Compact)
                .on_click(move |_, window, cx| use_parent(window, cx))
        });
        let slot = |button: Option<IconButton>| div().flex_none().w(px(24.)).flex().justify_center().children(button);

        let select = self.on_select;
        let mut row = div()
            .id(self.id)
            .role(Role::Row)
            .aria_label(self.label)
            .aria_selected(self.selected)
            .test_support()
            .relative()
            .w_full()
            .h(px(32.))
            .flex()
            .items_center()
            .pr(Space::S1.px())
            .gap(Space::S1.px())
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .child(div().absolute().left_0().top(px(4.)).bottom(px(4.)).w(px(3.)).rounded_r(px(2.)).when_some_bg(bar))
            .child(label)
            .child(value)
            .child(mark_slot)
            .child(slot(undo))
            .child(slot(use_parent));
        row = if self.selected { row.bg(p.accent.with_alpha(0.15).hsla()) } else { row.hover(move |s| s.bg(p.hover.with_alpha(0.5).hsla())) };
        if let Some(select) = select {
            row = row.on_mouse_down(MouseButton::Left, move |_, window, cx| select(window, cx));
        }
        row
    }
}

/// The value before this session's change, struck through.
fn struck(was: SharedString, cx: &App) -> impl IntoElement + use<> {
    let p = Theme::get(cx).palette;
    let (size, line, _, mono) = Text::MonoSmall.metrics();
    let shown = if was.is_empty() { SharedString::from("(empty)") } else { was };
    div()
        .id("was")
        .flex_shrink(1.)
        .min_w_0()
        .max_w(px(160.))
        .truncate()
        .text_size(size)
        .line_height(line)
        .font_family(mono.family())
        .text_color(p.subtle.hsla())
        .line_through()
        .role(Role::Label)
        .aria_label(SharedString::from(format!("Was {shown}")))
        .test_support()
        .tooltip(super::tip(format!("Was {shown}")))
        .child(shown)
}

/// The 22 px mark slot: ⚠ with the problem, or ⊘ with the reason the row is disabled.
fn mark(problem: Option<SharedString>, disabled: Option<SharedString>, cx: &App) -> impl IntoElement + use<> {
    let p = Theme::get(cx).palette;
    let mark = match (problem, disabled) {
        (Some(problem), _) => Some((Icon::Warning, p.danger, problem)),
        (None, Some(reason)) => Some((Icon::Ban, p.subtle, reason)),
        (None, None) => None,
    };
    div().flex_none().w(px(22.)).h_full().flex().items_center().justify_center().children(mark.map(|(icon, color, text)| {
        div()
            .id("mark")
            .role(Role::Image)
            .aria_label(text.clone())
            .test_support()
            .text_color(color.hsla())
            .tooltip(super::tip(text))
            .child(icon.small())
    }))
}

/// A background only when there is a colour.
trait WhenSomeBg: gpui_kit::Styled + Sized {
    fn when_some_bg(self, color: Option<crate::color::Oklch>) -> Self {
        match color {
            Some(c) => self.bg(c.hsla()),
            None => self,
        }
    }
}

impl<E: gpui_kit::Styled> WhenSomeBg for E {}
