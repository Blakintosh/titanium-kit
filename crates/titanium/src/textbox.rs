//! The text box Titanium owns: the frame, edge, focus ring, prefix, suffix and clear button around base's editing engine
//! (`InputState` for one line, `TextareaState` for several). It replaces Kit's styled `Input` and `Textarea` elements; the
//! states are base's own, so `TextInput` and `TextAreaState` are unchanged for the apps.
//!
//! Behaviour carried over from Apex's patch to Kit's input: the clear button inside the box is named "Clear".

use std::rc::Rc;

use gpui_kit::base::input::{InputEditorStyle, InputState, Textarea as BaseTextarea, Input as BaseInputElement, TextareaState};
use gpui_kit::base::{InputBase, StyledExt as _, TestSupportExt as _};
use crate::chrome_button::Size;
use gpui_kit::{
    AccessibleAction, AnyElement, App, DefiniteLength, Entity, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StyleRefinement, Styled, TextAlign, Window, div, px,
};
use gpui_kit::StatefulInteractiveElement as _;

use crate::theme::Theme;
use crate::tokens::Radius;

/// The state a box edits.
#[derive(Clone)]
enum Source {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

macro_rules! each {
    ($source:expr, |$s:ident| $body:expr) => {
        match $source {
            Source::Line($s) => $body,
            Source::Area($s) => $body,
        }
    };
}

impl Source {
    fn multi_line(&self) -> bool {
        matches!(self, Source::Area(_))
    }
}

/// A text box over base's engine.
#[derive(IntoElement)]
pub(crate) struct TextBox {
    source: Source,
    style: StyleRefinement,
    size: Size,
    prefix: Option<AnyElement>,
    suffix: Option<AnyElement>,
    trailing: Option<AnyElement>,
    height: Option<DefiniteLength>,
    appearance: bool,
    bordered: bool,
    ghost: bool,
    focus_bordered: bool,
    cleanable: bool,
    disabled: bool,
    readonly: bool,
    aria_label: Option<SharedString>,
}

impl TextBox {
    pub(crate) fn new(state: &Entity<InputState>) -> Self {
        Self::with(Source::Line(state.clone()))
    }

    pub(crate) fn area(state: &Entity<TextareaState>) -> Self {
        Self::with(Source::Area(state.clone()))
    }

    fn with(source: Source) -> Self {
        TextBox {
            source,
            style: StyleRefinement::default(),
            size: Size::default(),
            prefix: None,
            suffix: None,
            trailing: None,
            height: None,
            appearance: true,
            bordered: true,
            ghost: false,
            focus_bordered: true,
            cleanable: false,
            disabled: false,
            readonly: false,
            aria_label: None,
        }
    }

    pub(crate) fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    pub(crate) fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix = Some(prefix.into_any_element());
        self
    }

    pub(crate) fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }

    /// A slot flush with the box's right edge, behind a hairline (a picker's button, so the pair reads as one combo
    /// box). It is occluded from the text's own press handling, so a press on it never puts the caret in the text.
    pub(crate) fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }

    /// The height of a multi-line box. A single line is sized by its `Size` (or `Styled::h`).
    pub(crate) fn h(mut self, height: impl Into<DefiniteLength>) -> Self {
        self.height = Some(height.into());
        self
    }

    /// Without it the box has no fill or edge: bare text in a row.
    pub(crate) fn appearance(mut self, appearance: bool) -> Self {
        self.appearance = appearance;
        self
    }

    /// Quiet at rest (a property editor in a row): a whisper of the recess and no edge until the pointer is on the
    /// row or the box. See [`WellExt::well`].
    pub(crate) fn ghost(mut self, ghost: bool) -> Self {
        self.ghost = ghost;
        self
    }

    /// A danger edge set by the caller wins over the focus ring when this is off.
    pub(crate) fn focus_bordered(mut self, bordered: bool) -> Self {
        self.focus_bordered = bordered;
        self
    }

    /// Shows a clear button while the box has text.
    pub(crate) fn cleanable(mut self, cleanable: bool) -> Self {
        self.cleanable = cleanable;
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }
}

impl TextBox {
    pub(crate) fn with_size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl Styled for TextBox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn pad_x(size: Size) -> Pixels {
    match size {
        Size::Large => px(10.),
        Size::Medium | Size::Small => px(8.),
        Size::XSmall => px(4.),
    }
}

/// A single-line box is a control like any other: `ControlSize`'s height and that size's text style, so a text box,
/// a dropdown and a button in one row are the same height and set in the same size.
fn control(size: Size) -> crate::tokens::ControlSize {
    match size {
        Size::Large => crate::tokens::ControlSize::Large,
        Size::Medium => crate::tokens::ControlSize::Default,
        Size::Small | Size::XSmall => crate::tokens::ControlSize::Compact,
    }
}

fn pad_y(size: Size) -> Pixels {
    match size {
        Size::Large => px(10.),
        Size::Medium => px(8.),
        Size::Small => px(2.),
        Size::XSmall => px(0.),
    }
}

/// The share of the full `sunken` fill a ghost well keeps at rest: enough that an empty field still reads as a place
/// to type, little enough that a column of them is calm.
const GHOST_WASH: f32 = 0.55;

/// The share of the pane rim a ghost well's edge keeps at rest: the field has a shape without drawing a box.
const GHOST_EDGE: f32 = 0.65;

/// How a value well looks right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Well {
    /// Quiet at rest: a whisper of the recess and a faint edge. The full well comes up while the
    /// pointer is on the property row ([`crate::props::ROW_GROUP`]) or on the well.
    pub(crate) ghost: bool,
    /// The accent ring is up, so hover leaves the edge alone (GPUI applies hover after focus styles).
    pub(crate) ring: bool,
    /// Hover answers. Off while disabled, or while the caller's own edge (danger, an open list) holds.
    pub(crate) live: bool,
    /// Disabled: the fill at half strength.
    pub(crate) dim: bool,
}

/// What a value well wears: the recess (`sunken`, darker than everything in a dark theme, a touch below paper in a
/// light one), a quiet hairline that firms up under the pointer, `Radius::Sm`. A boxed well also gets the recess's
/// inner shadow ([`crate::elevation::recessed`]), which is what reads as "pressed in"; none under a contrast theme.
pub(crate) trait WellExt: InteractiveElement + Styled + Sized {
    fn well(self, well: Well, cx: &App) -> Self {
        let theme = Theme::get(cx);
        let p = theme.palette;
        let forced = crate::theme::forced_colors(cx);
        // Under a contrast theme edges carry meaning: no whisper tints, the edge stays.
        let ghost = well.ghost && !forced;
        let sunken = p.sunken.hsla();
        let dim = |c: Hsla| if well.dim { c.opacity(0.5) } else { c };
        // `ghost` is never set under a contrast theme, so the faint resting edge is a theme's own pane rim.
        let (fill, edge) = if ghost {
            (sunken.opacity(GHOST_WASH), crate::elevation::pane_rim(cx).opacity(GHOST_EDGE))
        } else {
            (sunken, p.border.hsla())
        };
        let mut this = self.bg(dim(fill)).border_1().border_color(edge).rounded(Radius::Sm.px());
        if !ghost && !forced {
            this = this.shadow(crate::elevation::recessed(cx));
        }
        if well.live && !well.ring {
            let strong = p.border_strong.hsla();
            this = this.hover(move |s| s.bg(sunken).border_color(strong));
            if ghost {
                this = this.group_hover(crate::props::ROW_GROUP, move |s| s.bg(sunken).border_color(strong));
            }
        }
        this
    }
}

impl<T: InteractiveElement + Styled + Sized> WellExt for T {}

/// The face of trailing chrome a ghost editor reveals (a number's − +, a path's Browse, a reference's follow arrow):
/// it shows while `shown` (the field is hovered, focused or boxed) or while the pointer is anywhere on the property
/// row. Wrap the button's content, never the button: the button keeps its room, its accessibility node and its hit
/// area at rest, and an element at opacity 0 counts as not visible to tests and Chase.
pub(crate) fn reveal(content: impl IntoElement, shown: bool) -> gpui_kit::Div {
    let face = div().flex().items_center().justify_center().child(content);
    if shown { face } else { face.opacity(0.).group_hover(crate::props::ROW_GROUP, |s| s.opacity(1.)) }
}

impl RenderOnce for TextBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let p = theme.palette;
        let (fg, subtle, ring) = (Theme::hsla(p.fg), Theme::hsla(p.subtle), Theme::hsla(p.accent));
        let multi = self.source.multi_line();
        let source = self.source.clone();

        each!(&source, |s| {
            s.update(cx, |state, _| {
                state.set_editor_style(InputEditorStyle {
                    foreground: fg,
                    muted_foreground: subtle,
                    background: Theme::hsla(p.sunken),
                    border: Theme::hsla(p.border),
                    selection: Theme::hsla(p.accent).alpha(0.3),
                    caret: fg,
                    ..Default::default()
                });
                state.set_editor_paddings(if multi {
                    gpui_kit::Edges { top: pad_y(self.size), right: pad_x(self.size), bottom: pad_y(self.size), left: pad_x(self.size) }
                } else {
                    gpui_kit::Edges::default()
                });
            });
            s.update(cx, |state, cx| {
                state.set_disabled(self.disabled, cx);
                state.set_readonly(self.readonly, cx);
                state.set_text_align(self.style.text.text_align.unwrap_or(TextAlign::Left), cx);
            });
        });
        install_context_menu(&source, cx);

        let (editable, empty, state_id) = each!(&source, |s| {
            let state = s.read(cx);
            let p = state.presentation();
            (p.is_editable(), state.text().len() == 0, s.entity_id())
        });
        let placeholder: SharedString = each!(&source, |s| s.read(cx).presentation().placeholder().clone());
        let masked = each!(&source, |s| s.read(cx).presentation().is_masked());

        let frame_focus = window.use_keyed_state(("input-frame-focus", state_id), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let focused = !self.disabled && (each!(&source, |s| s.read(cx).has_selection_focus(window, cx)) || frame_focus.contains_focused(window, cx));
        let ring_on = focused && self.appearance && self.bordered && self.focus_bordered;
        // A caller's own edge (a danger edge on invalid text) holds: hover doesn't repaint it.
        let well = Well { ghost: self.ghost, ring: ring_on, live: !self.disabled && self.style.border_color.is_none(), dim: self.disabled };

        let aria = self.aria_label.or_else(|| (!placeholder.is_empty()).then(|| placeholder.clone()));
        let value = (window.is_a11y_active() || cfg!(feature = "test-support")) && !masked;
        let value = value.then(|| each!(&source, |s| s.read(cx).text().to_string()));

        let gap = match self.size {
            Size::Small => px(4.),
            Size::Large => px(8.),
            Size::Medium | Size::XSmall => px(6.),
        };
        let show_clear = self.cleanable && editable && !empty && !multi;
        let has_suffix = self.suffix.is_some() || show_clear;
        let disabled = self.disabled;

        let engine: AnyElement = match &source {
            Source::Line(s) => BaseInputElement::new(s).into_any_element(),
            Source::Area(s) => BaseTextarea::new(s).into_any_element(),
        };

        let mut frame = InputBase::new(("input", state_id))
            .focused(focused)
            .disabled(disabled)
            .track_focus(&frame_focus)
            .role(if multi { Role::MultilineTextInput } else { Role::TextInput })
            .when_disabled(disabled)
            .styles(|styles| styles.focused(|style| style.when_ring(self.appearance && self.bordered && self.focus_bordered, ring)))
            .when_some_label(aria)
            .when_some_placeholder((!placeholder.is_empty()).then(|| placeholder.clone()))
            .when_some_value(value)
            .on_a11y_action(AccessibleAction::Focus, {
                let source = source.clone();
                move |_, window, cx| {
                    each!(&source, |s| {
                        if !s.read(cx).presentation().is_disabled() {
                            s.update(cx, |state, cx| state.focus(window, cx));
                        }
                    })
                }
            });
        if editable {
            frame = frame.on_a11y_action(AccessibleAction::SetValue, {
                let source = source.clone();
                move |data, window, cx| {
                    let Some(gpui_kit::accesskit::ActionData::Value(value)) = data else { return };
                    each!(&source, |s| s.update(cx, |state, cx| state.replace_all(value.to_string(), window, cx)));
                }
            });
        }
        let mut frame = frame
            .flex()
            .size_full()
            .when_single(!multi, pad_x(self.size), px(0.))
            .input_height(self.size)
            .input_text(self.size)
            .items_center()
            .when_multi(multi, self.height)
            .when_appearance(self.appearance, well, cx)
            .items_center()
            .gap(gap)
            .refine_style(&self.style);
        if multi {
            // The engine draws its own scrolling and padding; the frame only holds it.
        }
        if let Some(prefix) = self.prefix {
            frame = frame.child(div().when_dim(disabled).child(prefix));
        }
        frame = frame.child(engine);
        if has_suffix {
            let clear = show_clear.then(|| clear_button(&source, fg, cx));
            let inset = if show_clear && self.suffix.is_none() { px(2.) } else { pad_x(self.size) };
            frame = frame.pr(inset).child(
                div()
                    .id("suffix")
                    .flex()
                    .items_center()
                    .gap(gap)
                    .cursor_default()
                    .when_dim(disabled)
                    .children(clear)
                    .children(self.suffix),
            );
        }
        if let Some(trailing) = self.trailing {
            frame = frame.pr(px(0.)).child(trailing_slot(trailing, Theme::hsla(p.border)));
        }
        frame
    }
}

/// The clear button inside a box with text. Apex: it had no name for assistive technology.
fn clear_button(source: &Source, fg: Hsla, cx: &App) -> impl IntoElement + use<> {
    let hover = crate::primitives::neutral_wash(cx);
    let source = source.clone();
    div()
        .id("clean")
        .test_support()
        .role(Role::Button)
        .aria_label("Clear")
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(crate::tokens::ControlSize::Compact.height())
        .rounded(Radius::Xs.px())
        .hover(move |s| s.bg(hover))
        .tooltip(|window, cx| crate::tooltip::view("Clear", window, cx))
        .cursor_pointer()
        .text_color(fg)
        .child(crate::icon::Icon::Close.xsmall())
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_, window, cx| {
            each!(&source, |s| {
                s.update(cx, |state, cx| state.clean(window, cx));
                s.update(cx, |state, cx| state.focus(window, cx));
            })
        })
}

/// The trailing slot: flush with the edge, it runs the box's inner height, its corners follow the box's, and the
/// hairline before it is the box's own edge colour, so the two read as one control. It occludes the box behind it, so
/// a press on it never reaches the text's own press handling.
fn trailing_slot(trailing: AnyElement, edge: Hsla) -> impl IntoElement {
    let inner = Radius::Sm.px() - px(1.);
    div()
        .id("trailing")
        .occlude()
        .flex_none()
        .h_full()
        .flex()
        .items_center()
        .border_l_1()
        .border_color(edge)
        .rounded_tr(inner)
        .rounded_br(inner)
        .cursor_default()
        .child(trailing)
}

/// Cut, Copy, Paste and Select All, from the engine's own capabilities, in Windows' own popup menu (it can reach
/// outside the window, and looks like every other text box's). The chosen line's action goes to the text box.
fn install_context_menu(source: &Source, cx: &mut App) {
    use gpui_kit::base::input::{Copy, Cut, Paste, SelectAll};
    use winx::popup_menu::{PopupItem, popup};
    let handler = Rc::new(move |_: gpui_kit::base::input::NativeMenu, caps: gpui_kit::base::input::InputContextMenuCapabilities, position: gpui_kit::Point<Pixels>, window: &mut Window, cx: &mut App| {
        let editable = !caps.is_disabled() && !caps.is_readonly();
        let (copyable, dark) = (caps.is_copyable(), Theme::get(cx).id.is_dark());
        let scale = window.scale_factor();
        #[allow(clippy::cast_possible_truncation)]
        let (x, y) = ((f32::from(position.x) * scale).round() as i32, (f32::from(position.y) * scale).round() as i32);
        let handle = window.window_handle();
        // The menu's tracking loop blocks, so it runs once this event has been handled, not inside it.
        cx.spawn(async move |cx| {
            let items = [
                PopupItem::Item { label: "Cut", disabled: !(editable && copyable) },
                PopupItem::Item { label: "Copy", disabled: !copyable },
                PopupItem::Item { label: "Paste", disabled: !editable },
                PopupItem::Separator,
                PopupItem::Item { label: "Select All", disabled: false },
            ];
            let Some(chosen) = popup(&items, x, y, dark) else { return };
            let action: Box<dyn gpui_kit::Action> = match chosen {
                0 => Box::new(Cut),
                1 => Box::new(Copy),
                2 => Box::new(Paste),
                _ => Box::new(SelectAll),
            };
            cx.update(move |cx| {
                let _ = handle.update(cx, move |_, window, cx| window.dispatch_action(action, cx));
            });
        })
        .detach();
    });
    each!(source, |s| s.update(cx, |state, _| state.on_context_menu(handler.clone())));
}

/// The few conditional builders the frame chain uses, kept off the main flow.
trait FrameExt: Sized {
    fn when_disabled(self, disabled: bool) -> Self;
    fn when_some_label(self, label: Option<SharedString>) -> Self;
    fn when_some_placeholder(self, placeholder: Option<SharedString>) -> Self;
    fn when_some_value(self, value: Option<String>) -> Self;
    fn when_single(self, single: bool, x: Pixels, y: Pixels) -> Self;
    fn input_height(self, size: Size) -> Self;
    fn input_text(self, size: Size) -> Self;
    fn when_multi(self, multi: bool, height: Option<DefiniteLength>) -> Self;
    fn when_appearance(self, on: bool, well: Well, cx: &App) -> Self;
}

impl FrameExt for InputBase {
    fn when_disabled(self, disabled: bool) -> Self {
        if disabled { self.capture_any_mouse_down(|_, _, cx| cx.stop_propagation()) } else { self }
    }

    fn when_some_label(self, label: Option<SharedString>) -> Self {
        match label {
            Some(label) => self.aria_label(label),
            None => self,
        }
    }

    fn when_some_placeholder(self, placeholder: Option<SharedString>) -> Self {
        match placeholder {
            Some(p) => self.aria_placeholder(p),
            None => self,
        }
    }

    fn when_some_value(self, value: Option<String>) -> Self {
        match value {
            Some(v) => self.aria_value(v),
            None => self,
        }
    }

    fn when_single(self, single: bool, x: Pixels, y: Pixels) -> Self {
        if single { self.px(x).py(y) } else { self }
    }

    fn input_height(self, size: Size) -> Self {
        self.h(control(size).height())
    }

    fn input_text(self, size: Size) -> Self {
        let (size, line, _, _) = control(size).text().metrics();
        self.text_size(size).line_height(line)
    }

    fn when_multi(self, multi: bool, height: Option<DefiniteLength>) -> Self {
        if !multi {
            return self;
        }
        let this = self.h_auto();
        match height {
            Some(h) => this.h(h),
            None => this,
        }
    }

    fn when_appearance(self, on: bool, well: Well, cx: &App) -> Self {
        if on { self.well(well, cx) } else { self }
    }
}

trait DimExt: Sized {
    fn when_dim(self, dim: bool) -> Self;
}

impl<T: Styled> DimExt for T {
    fn when_dim(self, dim: bool) -> Self {
        if dim { self.opacity(0.5) } else { self }
    }
}

trait RingExt: Sized {
    fn when_ring(self, on: bool, ring: gpui_kit::Hsla) -> Self;
}

impl RingExt for gpui_kit::base::StateStyle {
    fn when_ring(self, on: bool, ring: gpui_kit::Hsla) -> Self {
        if on { self.border_1().border_color(ring) } else { self }
    }
}
