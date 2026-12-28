//! L3 `Dialog`: the one dialog anatomy (blackbird-craft). Header (title, optional subtitle), body, footer with an
//! inline status on the left and buttons on the right: Cancel, then exactly one primary verb.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::dialog_layer::DialogBuilder;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Role, SharedString, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _, Window, div, px,
};

use crate::button::{Button, ButtonKind};
use crate::primitives::text;
use crate::theme::{Fg, Theme};
use crate::tokens::{ControlSize, Space, Text, Width};

/// A button verb. Dialog buttons say what they do ("Create", "Rename", "Publish update"), never "OK".
#[derive(Clone, Debug)]
pub struct Verb(SharedString);

const BANNED: [&str; 6] = ["OK", "Ok", "Yes", "No", "Submit", "Confirm"];

impl Verb {
    pub fn new(label: impl Into<SharedString>) -> Self {
        let label = label.into();
        debug_assert!(!BANNED.contains(&label.as_ref()), "dialog buttons name their action, not {label:?}");
        Verb(label)
    }
}

static DEFAULT_WIDTH: AtomicU8 = AtomicU8::new(0);
static CONFIRM_FOCUSES_CANCEL: AtomicBool = AtomicBool::new(false);

/// The width a dialog opens at when it doesn't say (480 unless an app says otherwise; Apex's cards are 430).
pub fn set_default_width(width: Width) {
    DEFAULT_WIDTH.store(
        match width {
            Width::Dialog430 => 1,
            Width::Dialog560 => 2,
            _ => 0,
        },
        Ordering::Relaxed,
    );
}

fn default_width() -> Width {
    match DEFAULT_WIDTH.load(Ordering::Relaxed) {
        1 => Width::Dialog430,
        2 => Width::Dialog560,
        _ => Width::Dialog480,
    }
}

/// Whether [`confirm`] opens with Cancel focused, so a reflexive Enter lands on the safe choice (false unless an app
/// says otherwise).
pub fn set_confirm_focuses_cancel(on: bool) {
    CONFIRM_FOCUSES_CANCEL.store(on, Ordering::Relaxed);
}

pub type DialogAction = Rc<dyn Fn(&mut Window, &mut App)>;
/// Decides whether Cancel or Esc may close the dialog (true closes); see [`DialogSpec::guard_close`].
pub type DialogGuard = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// What a dialog shows on this render.
pub struct DialogSpec {
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub width: Width,
    pub body: AnyElement,
    pub primary: Verb,
    pub on_primary: DialogAction,
    /// A destructive primary is drawn as Danger, and Enter doesn't trigger it.
    pub destructive: bool,
    /// The primary can't run yet; the reason is its tooltip.
    pub blocked: Option<SharedString>,
    /// Work is running: inputs lock and the primary shows busy.
    pub busy: bool,
    /// The last failure, inline in the footer. The dialog stays open with the input intact.
    pub error: Option<SharedString>,
    pub cancel: SharedString,
    /// Shown on the left of the footer when there's no error: a status line or one link-style action.
    pub status: Option<AnyElement>,
    /// A second, non-accent action beside the primary ("Choose" dialogs).
    pub secondary: Option<(SharedString, DialogAction)>,
    /// A message with nothing to confirm: no primary, and the close button takes the accent and Enter.
    pub informational: bool,
    /// Asked before Cancel or Esc closes the dialog (an upload in flight asks first).
    pub guard: Option<DialogGuard>,
    /// Runs whenever Cancel or Esc closes the dialog.
    pub on_close: Option<DialogAction>,
    /// Only Cancel shows (while the work can only be stopped).
    pub hide_primary: bool,
    /// Cancel is disabled (the reason is its tooltip), even with a guard: work that can't be stopped.
    pub cancel_locked: Option<SharedString>,
    /// Cancel takes the keyboard when the dialog opens (not again on later renders).
    pub focus_cancel: bool,
}

impl DialogSpec {
    pub fn new(title: impl Into<SharedString>, body: impl IntoElement, primary: Verb, on_primary: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        DialogSpec {
            title: title.into(),
            subtitle: None,
            width: default_width(),
            body: body.into_any_element(),
            primary,
            on_primary: Rc::new(on_primary),
            destructive: false,
            blocked: None,
            busy: false,
            error: None,
            cancel: "Cancel".into(),
            status: None,
            secondary: None,
            informational: false,
            guard: None,
            on_close: None,
            hide_primary: false,
            cancel_locked: None,
            focus_cancel: false,
        }
    }

    /// A message with one button that closes it (`close`, usually "Close"), drawn as the accent and run by Enter.
    pub fn message(title: impl Into<SharedString>, body: impl IntoElement, close: impl Into<SharedString>) -> Self {
        let close = close.into();
        let mut spec = DialogSpec::new(title, body, Verb(close.clone()), crate::dialog_layer::close);
        spec.informational = true;
        spec.cancel = close;
        spec
    }
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
    pub fn width(mut self, width: Width) -> Self {
        self.width = width;
        self
    }
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    pub fn blocked(mut self, reason: Option<SharedString>) -> Self {
        self.blocked = reason;
        self
    }
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error;
        self
    }
    pub fn cancel(mut self, label: impl Into<SharedString>) -> Self {
        self.cancel = label.into();
        self
    }
    /// The footer's left side when there's no error.
    pub fn status(mut self, status: impl IntoElement) -> Self {
        self.status = Some(status.into_any_element());
        self
    }
    /// A second action, drawn as a secondary button between Cancel and the primary.
    pub fn secondary(mut self, label: impl Into<SharedString>, action: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.secondary = Some((label.into(), Rc::new(action)));
        self
    }
    /// Cancel and Esc ask `guard` first, and close only when it returns true.
    pub fn guard_close(mut self, guard: impl Fn(&mut Window, &mut App) -> bool + 'static) -> Self {
        self.guard = Some(Rc::new(guard));
        self
    }
    pub fn on_close(mut self, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }
    /// Cancel is disabled while `reason` is set, and Esc does nothing (work that can't be stopped).
    pub fn lock_cancel(mut self, reason: Option<SharedString>) -> Self {
        self.cancel_locked = reason;
        self
    }
    /// Opens with Cancel focused: for a choice where the primary can't be undone, Enter or Space lands on the safe one.
    pub fn focus_cancel(mut self) -> Self {
        self.focus_cancel = true;
        self
    }
    pub fn hide_primary(mut self, hide: bool) -> Self {
        self.hide_primary = hide;
        self
    }
}

/// Opens a dialog whose content is rebuilt from `build` on every render, so busy/error/validation states stay live.
pub fn open(window: &mut Window, cx: &mut App, build: impl Fn(&mut Window, &mut App) -> DialogSpec + 'static) {
    let first = Cell::new(true);
    crate::tokens::motion::sync(cx);
    crate::dialog_layer::open(window, cx, move |dialog: DialogBuilder, window, cx| {
        let spec = build(window, cx);
        compose(spec, &first, dialog, cx)
    });
}

/// A dialog drawn in place at rest, for the gallery: the same anatomy [`open`] lays out, on its sheet.
pub(crate) fn preview(spec: DialogSpec, cx: &App) -> AnyElement {
    let first = Cell::new(false);
    crate::dialog_layer::preview(|dialog| compose(spec, &first, dialog, cx), cx)
}

/// Lays `spec` out as the layer's dialog: header, body, and the footer with its status and buttons. `first` is true
/// until the dialog's first draw has happened.
fn compose(spec: DialogSpec, first: &Cell<bool>, dialog: DialogBuilder, cx: &App) -> DialogBuilder {
    // A calm heading: the sheet's edge and shadow already say "dialog", so the title needn't shout.
    let header = div()
        .flex()
        .flex_col()
        .gap(Space::S1.px())
        .child(text(Text::SectionHeading, spec.title.clone()))
        .children(spec.subtitle.clone().map(|s| text(Text::Body, s).fg(Fg::Muted)));
    let cancel_kind = if spec.informational { ButtonKind::Primary } else { ButtonKind::Secondary };
    let (guard, closed) = (spec.guard.clone(), spec.on_close.clone());
    let mut cancel = Button::new("dialog-cancel", spec.cancel.clone()).kind(cancel_kind).on_click(move |_, window, cx| {
        if guard.as_ref().is_none_or(|g| g(window, cx)) {
            crate::dialog_layer::close(window, cx);
            if let Some(closed) = &closed {
                closed(window, cx);
            }
        }
    });
    // A guarded dialog's Cancel stays live while busy: it's how the work is stopped.
    if spec.busy && !spec.informational && spec.guard.is_none() {
        cancel = cancel.disabled("Wait for it to finish.");
    }
    if let Some(reason) = spec.cancel_locked.clone() {
        cancel = cancel.disabled(reason);
    }
    // Once, on the dialog's first draw: later draws mustn't pull the keyboard back from where the user went.
    if spec.focus_cancel && first.replace(false) {
        cancel = cancel.focus_now(true);
    }
    let primary = (!spec.informational).then(|| {
        let action = spec.on_primary.clone();
        let mut b = Button::new("dialog-primary", spec.primary.0.clone())
            .kind(if spec.destructive { ButtonKind::Danger } else { ButtonKind::Primary })
            .busy(spec.busy)
            .on_click(move |_, window, cx| action(window, cx));
        if let Some(reason) = spec.blocked.clone() {
            b = b.disabled(reason).show_reason();
        }
        b
    });
    let secondary = spec.secondary.clone().map(|(label, action)| {
        let mut b = Button::new("dialog-secondary", label).on_click(move |_, window, cx| action(window, cx));
        if spec.busy {
            b = b.disabled("Wait for the current step to finish");
        }
        b
    });
    let (size, line, _, face) = Text::Body.metrics();
    let footer = footer_row(spec.error.clone(), spec.status, cx);
    // The accent button is always rightmost: in a message that's Close, after the secondary action.
    let footer = if spec.informational {
        footer.children(secondary).child(cancel)
    } else {
        footer.child(cancel).children(secondary).children(primary.filter(|_| !spec.hide_primary))
    };
    // Enter runs the primary, except a destructive one (a deliberate click) or one that can't run yet;
    // in a message it closes. The dialog closes itself on success, so this never closes it.
    let enter = spec.on_primary.clone();
    let runs_on_enter = spec.informational || (!spec.destructive && spec.blocked.is_none() && !spec.busy && !spec.hide_primary);
    let dialog = dialog.on_ok(move |_, window, cx| {
        if runs_on_enter {
            enter(window, cx);
        }
        false
    });
    let guard = spec.guard.clone();
    let locked = spec.cancel_locked.is_some();
    let closed = spec.on_close.clone();
    dialog
        .w(px(spec.width.px()))
        .on_cancel(move |_, window, cx| !locked && guard.as_ref().is_none_or(|g| g(window, cx)))
        .on_close(move |_, window, cx| {
            if let Some(closed) = &closed {
                closed(window, cx);
            }
        })
        .title(header)
        // GPUI Kit's dialog can't carry a name, so its body is the named dialog: screen readers announce the
        // title, and Chase finds it as `role:dialog "<title>"`.
        .child(
            div()
                .id("dialog-body")
                .role(Role::Dialog)
                .aria_label(spec.title.clone())
                .test_support()
                .flex()
                .flex_col()
                .gap(Space::S4.px())
                .text_size(size)
                .line_height(line)
                .font_family(face.family())
                .child(spec.body),
        )
        .footer(footer)
}

/// The footer's row before its buttons: the error, or else the status, on the left.
fn footer_row(error: Option<SharedString>, status: Option<AnyElement>, cx: &App) -> gpui_kit::Div {
    let p = Theme::get(cx).palette;
    let (size, line, _, face) = Text::Body.metrics();
    let left = match (error, status) {
        (Some(error), _) => div().text_color(p.danger.hsla()).child(error).into_any_element(),
        // A row, so a link-style button keeps its own width instead of stretching across the footer.
        // A long sentence wraps beside the buttons instead of running under them.
        (None, Some(status)) => div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .text_color(p.muted.hsla())
            .child(div().flex_1().min_w_0().child(status))
            .into_any_element(),
        (None, None) => div().into_any_element(),
    };
    // The footer is always a button's height, so a one-line status or error appearing beside the buttons moves
    // nothing; every button shares the row's centre line, so their labels share a baseline.
    div()
        .flex()
        .items_center()
        .gap(Space::S2.px())
        .w_full()
        .min_h(ControlSize::Default.height())
        .text_size(size)
        .line_height(line)
        .font_family(face.family())
        .child(div().flex_1().min_w_0().pr(Space::S2.px()).child(left))
}

/// Whether a dialog is open over the window.
pub fn is_open(window: &mut Window, cx: &mut App) -> bool {
    crate::dialog_layer::is_open(window, cx)
}

pub use crate::dialog_layer::DialogId;

/// The dialog on top of the window's stack (the palette shares it): the one [`close`] would close, whatever has focus.
/// Read it straight after [`open`] to name the dialog just opened, then close it only while it is still the top one:
/// `if top(window, cx) == Some(mine) { close(window, cx) }`. Not from inside a dialog's `build`, which runs while the
/// layer draws.
pub fn top(window: &Window, cx: &App) -> Option<DialogId> {
    crate::dialog_layer::top(window, cx)
}

pub fn close(window: &mut Window, cx: &mut App) {
    crate::dialog_layer::close(window, cx);
}

/// The one shared confirmation: a title, one paragraph, a verb and Cancel. A destructive verb is drawn as Danger.
/// `on_confirm` runs after the dialog closes. Use only for loss the Recycle Bin can't undo.
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    verb: Verb,
    destructive: bool,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) {
    let (title, message) = (title.into(), message.into());
    let on_confirm: DialogAction = Rc::new(on_confirm);
    open(window, cx, move |_, _| {
        let on_confirm = on_confirm.clone();
        let spec = DialogSpec::new(title.clone(), text(Text::Body, message.clone()), verb.clone(), move |window, cx| {
            crate::dialog_layer::close(window, cx);
            on_confirm(window, cx);
        });
        let spec = if CONFIRM_FOCUSES_CANCEL.load(Ordering::Relaxed) { spec.focus_cancel() } else { spec };
        if destructive { spec.destructive() } else { spec }
    });
}

/// The one shared message: a title, one paragraph and Close.
pub fn message(window: &mut Window, cx: &mut App, title: impl Into<SharedString>, message: impl Into<SharedString>) {
    let (title, message) = (title.into(), message.into());
    open(window, cx, move |_, _| {
        DialogSpec::new(title.clone(), text(Text::Body, message.clone()), Verb::new("Close"), crate::dialog_layer::close)
            .hide_primary(true)
            .cancel("Close")
    });
}

/// A labelled form field: label above, `S2`, the control, then a reserved line for its error or hint.
#[derive(gpui_kit::IntoElement)]
pub struct Field {
    label: SharedString,
    control: AnyElement,
    error: Option<SharedString>,
    hint: Option<SharedString>,
    action: Option<AnyElement>,
}

/// A box that takes its accessible name from the `Field` it is in.
pub trait Labelled: IntoElement {
    fn labelled(self, label: SharedString) -> Self;
}

impl Labelled for crate::field::TextField {
    fn labelled(self, label: SharedString) -> Self {
        self.accessible_name(label)
    }
}

impl Labelled for crate::media::TextArea {
    fn labelled(self, label: SharedString) -> Self {
        self.accessible_name(label)
    }
}

impl Field {
    pub fn new(label: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Field { label: label.into(), control: control.into_any_element(), error: None, hint: None, action: None }
    }
    /// A `TextField` or `TextArea` that screen readers know by the field's label. In `new` a box only has its
    /// placeholder for a name.
    pub fn input(label: impl Into<SharedString>, input: impl Labelled) -> Self {
        let label = label.into();
        Field::new(label.clone(), input.labelled(label))
    }
    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> Self {
        self.error = error.map(Into::into);
        self
    }
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    /// A fix at the end of the message line ("Use zm_my_map").
    pub fn action(mut self, action: Option<impl IntoElement>) -> Self {
        self.action = action.map(IntoElement::into_any_element);
        self
    }
}

impl gpui_kit::RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let (size, line, _, face) = Text::Caption.metrics();
        let note = match (self.error, self.hint) {
            (Some(e), _) => div().text_color(p.danger.hsla()).child(e),
            (None, Some(h)) => div().text_color(p.subtle.hsla()).child(h),
            (None, None) => div(),
        };
        div()
            .flex()
            .flex_col()
            .gap(Space::S2.px())
            .child(text(Text::BodyStrong, self.label))
            .child(self.control)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::S2.px())
                    .min_h(px(16.))
                    .mt(px(-4.))
                    .child(note.flex_1().min_w_0().text_size(size).line_height(line).font_family(face.family()))
                    // A compact button is 24 px; the line reserves 16, so the fix appearing never moves the form.
                    .children(self.action.map(|action| div().my(px(-4.)).child(action))),
            )
    }
}
