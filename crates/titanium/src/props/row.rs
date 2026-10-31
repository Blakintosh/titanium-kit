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

/// The label column of a form: as wide as its widest label plus 12 px, between 140 and 300 px. In a narrow pane a
/// row gives it at most 42 % of its width, and never less than 96 px, so the value keeps room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelColumn(f32);

impl LabelColumn {
    pub const MIN: f32 = 140.;
    pub const MAX: f32 = 300.;
    /// Room after the widest label.
    pub const PAD: f32 = 12.;
    /// The most of a narrow row the label takes.
    pub const NARROW_SHARE: f32 = 0.42;
    /// The least it takes, however narrow the row.
    pub const NARROW_MIN: f32 = 96.;

    /// The column for a widest label `widest` px wide.
    pub fn fit(widest: f32) -> Self {
        LabelColumn((widest + Self::PAD).clamp(Self::MIN, Self::MAX))
    }

    /// The column for `labels`, measured in the label face. Stops measuring once one reaches the maximum.
    pub fn measure<'a>(labels: impl IntoIterator<Item = &'a str>, window: &Window) -> Self {
        let (size, _, weight, face) = Text::Body.metrics();
        let mut font = gpui_kit::font(face.family());
        font.weight = weight;
        let mut widest = 0f32;
        for label in labels {
            if label.is_empty() {
                continue;
            }
            let run = gpui_kit::TextRun {
                len: label.len(),
                font: font.clone(),
                color: gpui_kit::Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().layout_line(label, size, &[run], None);
            widest = widest.max(f32::from(line.width));
            if widest + Self::PAD >= Self::MAX {
                break;
            }
        }
        Self::fit(widest)
    }

    pub fn px(self) -> f32 {
        self.0
    }
}

impl From<Width> for LabelColumn {
    fn from(width: Width) -> Self {
        LabelColumn(width.px())
    }
}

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
    label_width: LabelColumn,
    tip: Option<SharedString>,
    inherited: bool,
    tall: bool,
    parent_value: Option<SharedString>,
    editor: Option<(AnyElement, Option<FocusOf>)>,
    was: Option<SharedString>,
    strike: bool,
    problem: Option<SharedString>,
    disabled: Option<SharedString>,
    /// The row is disabled because the whole asset is read-only: no ⊘ mark, the reason is the editor's tooltip.
    read_only: bool,
    selected: bool,
    on_undo: Option<Handler>,
    on_use_parent: Option<Handler>,
    on_select: Option<Handler>,
    on_hint: Option<Handler>,
    wide: bool,
    bare: bool,
    own_hover: bool,
}

impl PropertyRow {
    /// `label_width` is the label column's width, the same for every row of a form (a `Width`, or a fitted
    /// [`LabelColumn`]).
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, label_width: impl Into<LabelColumn>) -> Self {
        PropertyRow {
            id: id.into(),
            label: label.into(),
            label_width: label_width.into(),
            tip: None,
            inherited: false,
            tall: false,
            parent_value: None,
            editor: None,
            was: None,
            strike: true,
            problem: None,
            disabled: None,
            read_only: false,
            selected: false,
            on_undo: None,
            on_use_parent: None,
            on_select: None,
            on_hint: None,
            wide: false,
            bare: false,
            own_hover: false,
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

    /// A last paragraph on the label's tooltip after the default (an extension's "From the X extension. Saved as …").
    /// Call it after [`Self::tip`].
    pub fn tip_note(mut self, note: impl Into<SharedString>) -> Self {
        let note = note.into();
        if !note.is_empty() {
            self.tip = Some(match self.tip.take() {
                Some(tip) => format!("{tip}

{note}").into(),
                None => note,
            });
        }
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

    /// The whole asset is read-only (a shipped stock asset), and why: the row is disabled like `disabled`, but it draws
    /// no ⊘ on every row; the reason is the tooltip of the value.
    pub fn read_only(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self.read_only = true;
        self
    }

    /// The value isn't the asset's own: it comes from its parent chain. The editor shows it quietly (its own
    /// `set_inherited`), and the label's tooltip says where it comes from.
    pub fn inherited(mut self, inherited: bool) -> Self {
        self.inherited = inherited;
        self
    }

    /// The editor is taller than one line (a list editor): the row grows to fit it, label and marks at the top.
    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    /// What the parent holds, for ↑'s tooltip ("Overrides parent value: X").
    pub fn parent_value(mut self, value: impl Into<SharedString>) -> Self {
        self.parent_value = Some(value.into());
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

    /// The value column grows to 640 px (a compound row: vectors, pair lists) instead of 360 (AP-PROP-02).
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// The pointer came to the row's ⊘ mark: the app may work out a better reason for it (what enables the row).
    pub fn on_hint(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_hint = Some(Rc::new(handler));
        self
    }

    /// No label column: the row is the editor and its marks alone, for an editor that a caption beside it already names
    /// (a matrix's selected square, AP-MTX-05).
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// The editor lights up its own items under the pointer (a slot list's rows), so the row doesn't.
    pub fn own_hover(mut self) -> Self {
        self.own_hover = true;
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
            .max_w(gpui_kit::relative(LabelColumn::NARROW_SHARE))
            .min_w(px(LabelColumn::NARROW_MIN))
            .h(px(32.))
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
        let tip = match (self.tip.clone(), self.inherited) {
            (Some(tip), true) => Some(SharedString::from(format!("{tip}\n\n{INHERITED}"))),
            (None, true) => Some(SharedString::from(INHERITED)),
            (tip, false) => tip,
        };
        if let Some(tip) = tip {
            label = label.tooltip(super::tip(tip));
        }

        let was = self.was.clone().filter(|_| self.strike).map(|was| struck(was, cx));
        let value = div()
            .flex_1()
            .min_w_0()
            .max_w(px(if self.wide { VALUE_WIDE } else { VALUE_WIDTH }))
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .children(self.editor.map(|(editor, _)| {
                let slot = div().id("value").flex_1().min_w_0().child(editor);
                match self.disabled.clone().filter(|_| self.read_only) {
                    Some(reason) => slot.tooltip(super::tip(reason)).into_any_element(),
                    None => slot.into_any_element(),
                }
            }))
            .children(was);

        let mark_slot = mark(self.problem.clone(), self.disabled.clone().filter(|_| !self.read_only), self.on_hint.clone(), cx);

        let undo = self.on_undo.filter(|_| changed).map(|undo| {
            let was = self.was.clone().unwrap_or_default();
            let was = if was.is_empty() { SharedString::from("(empty)") } else { was };
            IconButton::new("undo", Icon::Undo, format!("Undo change (was {was})"))
                .size(ControlSize::Compact)
                .on_click(move |_, window, cx| undo(window, cx))
        });
        let parent_tip = match &self.parent_value {
            Some(v) if v.is_empty() => SharedString::from("Overrides parent value: (empty)\nClick to revert to the inherited value."),
            Some(v) => SharedString::from(format!("Overrides parent value: {v}\nClick to revert to the inherited value.")),
            None => SharedString::from("Use the parent's value"),
        };
        let use_parent = self.on_use_parent.filter(|_| !changed).map(|use_parent| {
            IconButton::new("use-parent", Icon::ArrowUp, parent_tip)
                .size(ControlSize::Compact)
                .on_click(move |_, window, cx| use_parent(window, cx))
        });
        let slot = |button: Option<IconButton>| div().flex_none().w(px(24.)).h(px(32.)).flex().items_center().justify_center().children(button);

        let select = self.on_select;
        let mut row = div()
            .id(self.id)
            .role(Role::Row)
            .aria_label(self.label)
            .aria_selected(self.selected)
            .test_support()
            .relative()
            .w_full()
            .min_h(px(32.))
            .flex()
            .pr(Space::S1.px())
            .gap(Space::S1.px())
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            .child(div().absolute().left_0().top(px(4.)).bottom(px(4.)).w(px(3.)).rounded_r(px(2.)).when_some_bg(bar))
            .children((!self.bare).then_some(label))
            .child(value)
            .child(mark_slot)
            .child(slot(undo))
            .child(slot(use_parent));
        row = if self.tall { row.items_start().py(px(2.)) } else { row.h(px(32.)).items_center() };
        row = if self.selected {
            row.bg(p.accent.with_alpha(0.15).hsla())
        } else if self.own_hover {
            row
        } else {
            row.hover(move |s| s.bg(p.hover.with_alpha(0.5).hsla()))
        };
        if let Some(select) = select {
            row = row.on_mouse_down(MouseButton::Left, move |_, window, cx| select(window, cx));
        }
        row
    }
}

/// The value column's width: 360 px, 640 for a compound row (AP-PROP-02).
const VALUE_WIDTH: f32 = 360.;
const VALUE_WIDE: f32 = 640.;

/// The label's tooltip line for a value that comes from the parent chain.
const INHERITED: &str = "Inherited — matches the parent chain value.";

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
fn mark(problem: Option<SharedString>, disabled: Option<SharedString>, hint: Option<Handler>, cx: &App) -> impl IntoElement + use<> {
    let p = Theme::get(cx).palette;
    let mark = match (problem, disabled) {
        (Some(problem), _) => Some((Icon::Warning, p.danger, problem)),
        (None, Some(reason)) => Some((Icon::Ban, p.subtle, reason)),
        (None, None) => None,
    };
    div().flex_none().w(px(22.)).h_full().flex().items_center().justify_center().children(mark.map(|(icon, color, text)| {
        let hint = hint.filter(|_| matches!(icon, Icon::Ban));
        div()
            .id("mark")
            .role(Role::Image)
            .aria_label(text.clone())
            .test_support()
            .text_color(color.hsla())
            .tooltip(super::tip(text))
            .when_some_hint(hint)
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

/// The hover hint on a stateful element.
trait WhenSomeHint: gpui_kit::StatefulInteractiveElement + Sized {
    fn when_some_hint(self, hint: Option<Handler>) -> Self {
        match hint {
            Some(hint) => self.on_hover(move |hovered, window, cx| {
                if *hovered {
                    hint(window, cx);
                }
            }),
            None => self,
        }
    }
}

impl<E: gpui_kit::StatefulInteractiveElement> WhenSomeHint for E {}

#[cfg(test)]
mod tests {
    use super::{LabelColumn, PropertyRow};

    #[test]
    fn the_label_column_fits_the_widest_label_plus_12_between_140_and_300() {
        assert_eq!(LabelColumn::fit(100.).px(), 140.);
        assert_eq!(LabelColumn::fit(200.).px(), 212.);
        assert_eq!(LabelColumn::fit(400.).px(), 300.);
        assert_eq!(LabelColumn::from(crate::tokens::Width::FieldShort).px(), 160.);
    }

    #[test]
    fn a_tip_note_is_the_last_paragraph() {
        let row = PropertyRow::new("r", "Kick", LabelColumn::fit(100.))
            .tip("wtKick#", "Kick.", "")
            .tip_note("From the X extension. Saved as wtKick1, wtKick2… in the .gdtx beside the GDT.");
        assert_eq!(
            row.tip.as_deref(),
            Some("wtKick#

Kick.

Default: (empty)

From the X extension. Saved as wtKick1, wtKick2… in the .gdtx beside the GDT.")
        );
    }
}
