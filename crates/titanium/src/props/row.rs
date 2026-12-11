//! `PropertyRow`: one property in the asset editor.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, AnyView, App, ElementId, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, px,
};

use crate::button::IconButton;
use crate::icon::Icon;
use crate::menu::MenuEntry;
use crate::menu_view::ContextMenuExt as _;
use gpui_kit::base::ElementExt as _;
use crate::theme::Theme;
use crate::tokens::{ControlSize, Radius, Space, Text, Width};
use gpui_kit::AnimationExt as _;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type FocusOf = Rc<dyn Fn(&App) -> FocusHandle>;

/// The label column of a form: as wide as its widest label plus both text insets, between 140 and 300 px. In a narrow pane a
/// row gives it at most 42 % of its width, and never less than 96 px, so the value keeps room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelColumn(f32);

impl LabelColumn {
    pub const MIN: f32 = 140.;
    pub const MAX: f32 = 300.;
    /// Account for both the 12 px leading and 8 px trailing insets of the label.
    pub const PAD: f32 = 20.;
    /// The most of a narrow row the label takes.
    pub const NARROW_SHARE: f32 = 0.42;
    /// The least it takes, however narrow the row.
    pub const NARROW_MIN: f32 = 96.;

    /// The column for a widest label `widest` px wide.
    pub fn fit(widest: f32) -> Self {
        LabelColumn((widest.ceil() + Self::PAD).clamp(Self::MIN, Self::MAX))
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
    /// The old value was a colour: its chip stands before the struck text.
    was_color: Option<[f32; 4]>,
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
    menu: Vec<MenuEntry>,
    flash: Option<u64>,
}

impl PropertyRow {
    /// A one-line row's height, which a virtual list of rows counts on. A `tall` row is at least this.
    pub const HEIGHT: f32 = 32.;
    /// The readable measure: the most a row's highlight and content take, however wide the pane. A form in a pane
    /// wider than this paints no stripe across the empty space at the right; a narrower one uses its whole width.
    /// The section heading's hairline stops here too.
    pub const MEASURE: f32 = 960.;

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
            was_color: None,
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
            menu: Vec::new(),
            flash: None,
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

    /// [`Self::changed`] for a colour: the old colour as a 12 px chip and its hex (its alpha too, as a percent, when
    /// `show_alpha` and it isn't full), in place of the stored `r g b a` text. ↶'s tooltip names the same hex.
    pub fn changed_color(mut self, was: [f32; 4], show_alpha: bool) -> Self {
        self.was = Some(super::color::value_text(was, show_alpha).into());
        self.was_color = Some(if show_alpha { was } else { [was[0], was[1], was[2], 1.] });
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

    /// The row's right-click menu; no entries, no menu. The right press selects the row too (see [`Self::on_select`]).
    /// The value editor keeps its own menu (a text box's Cut, Copy and Paste): this one opens from the rest of the
    /// row.
    pub fn menu(mut self, entries: Vec<MenuEntry>) -> Self {
        self.menu = entries;
        self
    }

    /// Flash the row once for `pulse`: an accent wash that fades out over 800 ms, to show where a jump landed ("go to
    /// property"). Keep a counter, bump it on each jump and pass it to the row jumped to; the flash plays the first
    /// time the row is drawn with a new value and never again for that value, so passing it on every frame is right.
    ///
    /// The flash never moves anything (it is a layer behind the row). A row a virtual list drops and draws again
    /// before the flash ends picks up partway through its fade; one that comes back after it ended stays plain. With
    /// "Animation effects" off, or under a contrast theme, there is no flash.
    pub fn flash(mut self, pulse: u64) -> Self {
        self.flash = Some(pulse);
        self
    }

    /// A press anywhere on the row selects it.
    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl PropertyRow {
    /// The label column: the label in its ink, the tooltip, and a click that selects the row and puts the keyboard in
    /// the editor.
    fn label_column(&self, ink: crate::color::Oklch) -> impl IntoElement + use<> {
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
            .h(px(PropertyRow::HEIGHT))
            .flex()
            .items_center()
            .pl(Space::S3.px())
            .pr(Space::S2.px())
            .text_color(ink.hsla())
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
        label
    }
}

impl RenderOnce for PropertyRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let forced = crate::theme::forced_colors(cx);
        let changed = self.was.is_some();
        let look = Look::of(self.problem.is_some(), changed, self.selected, self.disabled.is_some(), self.inherited);
        let bar = look.bar.map(|role| role.of(&p));
        let (size, line, _, face) = Text::Body.metrics();

        let label = self.label_column(look.label.of(&p));

        // Where the editor is drawn: the row's own menu leaves a right press there to the editor.
        let editor_zone: crate::menu_view::MenuExcept = Rc::default();
        let zone = editor_zone.clone();
        let was_chip = self.was_color.map(|[r, g, b, a]| {
            div()
                .relative()
                .flex_none()
                .size(px(12.))
                .rounded(px(2.))
                .overflow_hidden()
                .border_1()
                .border_color(p.border_strong.hsla())
                .child(super::color::ColorSwatch::checker(&p, window).absolute().inset_0())
                .child(div().absolute().inset_0().bg(super::color::hsla([r, g, b], a)))
                .into_any_element()
        });
        let was = self.was.clone().filter(|_| self.strike).map(|was| struck(was, was_chip, cx));
        let value = div()
            .flex_1()
            .min_w_0()
            .max_w(px(if self.wide { VALUE_WIDE } else { VALUE_WIDTH }))
            .flex()
            .items_center()
            .gap(Space::S2.px())
            .children(self.editor.map(|(editor, _)| {
                let zone = zone.clone();
                let slot = div().id("value").flex_1().min_w_0().on_prepaint(move |bounds, _, _| zone.set(Some(bounds))).child(editor);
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
        // Only a clean override can revert to its parent. A changed row uses the same slot for undo.
        let action = div()
            .flex_none()
            .w(ControlSize::Compact.height())
            .h(px(PropertyRow::HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .children(undo.or(use_parent));

        // With "Animation effects" off, or under a contrast theme, a jump lands without a flash.
        let flash = self.flash.filter(|_| !forced && !cx.reduce_motion());
        let flash = flash.map(|pulse| (pulse, cx.default_global::<Flashes>().start(&self.id, pulse)));
        let plate = plate(look, self.selected, self.own_hover, flash, forced, cx);
        // The state bar sits on the highlight's left edge, square and crisp.
        let bar = div().absolute().left(Space::S1.px()).top(px(4.)).bottom(px(4.)).w(px(3.)).when_some_bg(bar);

        // The content keeps to the measure too, so the label column and the editor slot line up with the highlight.
        let mut content = div()
            .flex_1()
            .min_w_0()
            .max_w(px(PropertyRow::MEASURE))
            .flex()
            .pr(Space::S1.px())
            .gap(Space::S1.px())
            .children((!self.bare).then_some(label))
            .child(value)
            .child(mark_slot)
            .child(action);
        content = if self.tall { content.items_start().py(px(2.)) } else { content.h(px(PropertyRow::HEIGHT)).items_center() };

        let select = self.on_select;
        let mut row = div()
            .id(self.id)
            .role(Role::Row)
            .aria_label(self.label)
            .aria_selected(self.selected)
            .test_support()
            .group(super::ROW_GROUP)
            .relative()
            .w_full()
            .min_h(px(PropertyRow::HEIGHT))
            .flex()
            .text_size(size)
            .line_height(line)
            .font_family(face.family())
            // Values read in full ink against the quieter labels; an editor that draws its own text keeps its colour.
            .text_color(p.fg.hsla())
            .child(plate)
            .child(bar)
            .child(content);
        if !self.tall {
            row = row.h(px(PropertyRow::HEIGHT));
        }
        if let Some(select) = select {
            if !self.menu.is_empty() {
                let select = select.clone();
                row = row.on_mouse_down(MouseButton::Right, move |_, window, cx| select(window, cx));
            }
            row = row.on_mouse_down(MouseButton::Left, move |_, window, cx| select(window, cx));
        }
        if self.menu.is_empty() { row.into_any_element() } else { row.context_menu(Rc::new(self.menu)).except(editor_zone).into_any_element() }
    }
}

/// The value column's width: 360 px, 640 for a compound row (AP-PROP-02).
const VALUE_WIDTH: f32 = 360.;
const VALUE_WIDE: f32 = 640.;

/// How strongly a hovered row lifts: a whisper of the hover surface.
const HOVER_ALPHA: f32 = 0.5;
/// The selected row's wash. With the accent bar it reads as selected without a box.
const SELECTED_WASH: f32 = 0.10;
/// A changed row's warm tint, under its caution bar.
const CHANGED_WASH: f32 = 0.05;
/// A row with a problem: a touch stronger than changed, which it wins over.
const PROBLEM_WASH: f32 = 0.06;

/// How long an arrival flash takes to fade out.
const FLASH: std::time::Duration = std::time::Duration::from_millis(800);
/// The flash's opening strength: the accent at this alpha, fading to nothing.
const FLASH_PEAK: f32 = 0.28;

/// One colour role a row's state paints with, at an alpha for a wash.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Paint {
    Fg,
    Muted,
    Subtle,
    Accent(f32),
    Caution(f32),
    Danger(f32),
}

impl Paint {
    fn of(self, p: &crate::theme::Palette) -> crate::color::Oklch {
        match self {
            Paint::Fg => p.fg,
            Paint::Muted => p.muted,
            Paint::Subtle => p.subtle,
            Paint::Accent(a) => p.accent.with_alpha(a),
            Paint::Caution(a) => p.caution.with_alpha(a),
            Paint::Danger(a) => p.danger.with_alpha(a),
        }
    }
}

/// How a row's state reads: its label's ink, its left bar and its wash.
///
/// Labels recede so values carry the row: `muted`, lifted to `fg` when the row is selected, changed or has a problem
/// (the rows that want a look). A value inherited from the parent chain is quieter than one the asset sets itself: its
/// label is `subtle` (the editor shows the value quietly too), so an asset's own overrides stand out among the rows it
/// inherits. A disabled row is `subtle` whatever else it is. `subtle` holds WCAG AA on the card, the sunken well and a
/// hovered row in every theme (the tests below check it).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    label: Paint,
    bar: Option<Paint>,
    wash: Option<Paint>,
}

impl Look {
    fn of(problem: bool, changed: bool, selected: bool, disabled: bool, inherited: bool) -> Look {
        let label = if disabled {
            Paint::Subtle
        } else if selected || changed || problem {
            Paint::Fg
        } else if inherited {
            Paint::Subtle
        } else {
            Paint::Muted
        };
        let bar = if problem {
            Some(Paint::Danger(1.))
        } else if changed {
            Some(Paint::Caution(1.))
        } else if selected {
            Some(Paint::Accent(1.))
        } else {
            None
        };
        let wash = if selected {
            Some(Paint::Accent(SELECTED_WASH))
        } else if problem {
            Some(Paint::Danger(PROBLEM_WASH))
        } else if changed {
            Some(Paint::Caution(CHANGED_WASH))
        } else {
            None
        };
        Look { label, bar, wash }
    }
}

/// What a row paints behind itself, inset and capped at the measure so a wide pane shows no ribbon: its state's wash,
/// the hover whisper and the arrival flash. Painted first, so the content sits over it; none of it takes part in
/// layout.
fn plate(look: Look, selected: bool, own_hover: bool, flash: Option<(u64, std::time::Instant)>, forced: bool, cx: &App) -> gpui_kit::Div {
    let p = Theme::get(cx).palette;
    let mut plate = div().absolute().left_0().top_0().bottom_0().w_full().max_w(px(PropertyRow::MEASURE));
    if !forced {
        if let Some(wash) = look.wash {
            plate = plate.child(highlight().bg(wash.of(&p).hsla()));
        }
        if !selected && !own_hover {
            let hover = p.hover.with_alpha(HOVER_ALPHA).hsla();
            plate = plate.child(highlight().group_hover(super::ROW_GROUP, move |s| s.bg(hover)));
        }
        if let Some((pulse, start)) = flash.filter(|(_, start)| start.elapsed() < FLASH) {
            let accent = p.accent;
            plate = plate.child(highlight().with_animation(("flash", pulse), gpui_kit::Animation::new(FLASH), move |layer, _| {
                // The fade is read off the clock the flash started on, not the animation's own, so a row the list
                // drops and draws again mid-flash picks up where it was rather than starting over.
                layer.bg(accent.with_alpha(flash_alpha(start.elapsed())).hsla())
            }));
        }
    } else if selected {
        // A contrast theme has no tints: the selection is the system's highlight as an edge.
        plate = plate.child(highlight().border_1().border_color(p.accent.hsla()));
    }
    plate
}

/// One layer of the row's highlight: inset a pixel from the row's top and bottom and 4 px from its sides, rounded.
fn highlight() -> gpui_kit::Div {
    div().absolute().top(px(1.)).bottom(px(1.)).left(Space::S1.px()).right(Space::S1.px()).rounded(Radius::Xs.px())
}

/// The flashes started so far: which row, its pulse, and when it started. A row's newer pulse replaces its entry, and
/// the oldest go past a handful, so it stays small. An app global rather than a thread-local: a hot patch reaches a
/// thread-local of the crate being edited through the wrong slot (T-012).
#[derive(Default)]
struct Flashes(Vec<(ElementId, u64, std::time::Instant)>);

impl gpui_kit::Global for Flashes {}

impl Flashes {
    /// When the flash for `pulse` on row `id` started: now, the first time this pair is drawn.
    fn start(&mut self, id: &ElementId, pulse: u64) -> std::time::Instant {
        if let Some((_, _, start)) = self.0.iter().find(|(row, p, _)| row == id && *p == pulse) {
            return *start;
        }
        let now = std::time::Instant::now();
        self.0.retain(|(row, _, _)| row != id);
        if self.0.len() >= 16 {
            self.0.remove(0);
        }
        self.0.push((id.clone(), pulse, now));
        now
    }
}

/// The flash's alpha `elapsed` after it started: the peak, easing out to nothing (quadratic, so it fades fast at first
/// and settles gently).
fn flash_alpha(elapsed: std::time::Duration) -> f32 {
    let x = (elapsed.as_secs_f32() / FLASH.as_secs_f32()).clamp(0., 1.);
    FLASH_PEAK * (1. - x) * (1. - x)
}

/// The label's tooltip line for a value that comes from the parent chain.
const INHERITED: &str = "Inherited — matches the parent chain value.";

/// The value before this session's change, struck through.
fn struck(was: SharedString, chip: Option<AnyElement>, cx: &App) -> impl IntoElement + use<> {
    let p = Theme::get(cx).palette;
    let (size, line, _, mono) = Text::MonoSmall.metrics();
    let shown = if was.is_empty() { SharedString::from("(empty)") } else { was };
    // The chip (a colour's old value) is never struck or clipped: the text beside it gives way.
    div()
        .id("was")
        .flex()
        .items_center()
        .gap(Space::S1.px())
        .flex_shrink(1.)
        .min_w_0()
        .max_w(px(160.))
        .role(Role::Label)
        .aria_label(SharedString::from(format!("Was {shown}")))
        .test_support()
        .tooltip(super::tip(format!("Was {shown}")))
        .children(chip)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(size)
                .line_height(line)
                .font_family(mono.family())
                .text_color(p.subtle.hsla())
                .line_through()
                .child(shown),
        )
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
    use super::{FLASH, FLASH_PEAK, Flashes, HOVER_ALPHA, LabelColumn, Look, Paint, PropertyRow, flash_alpha};
    use crate::color::Oklch;

    /// WCAG 2 contrast of `ink` on `ground`.
    fn ratio(ink: Oklch, ground: Oklch) -> f32 {
        let lum = |c: Oklch| {
            let [r, g, b] = c.srgb().map(|v| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (x, y) = (lum(ink), lum(ground));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// `top` at `alpha` over `under`, mixed as the screen does (in encoded sRGB), back to a colour.
    fn over(top: Oklch, alpha: f32, under: Oklch) -> Oklch {
        let (t, u) = (top.srgb(), under.srgb());
        let mix = [0, 1, 2].map(|i| ((t[i] * alpha + u[i] * (1. - alpha)) * 255.).round() as u8);
        Oklch::from_srgb8(mix)
    }

    #[test]
    fn labels_recede_and_lift_with_the_row() {
        let plain = Look::of(false, false, false, false, false);
        assert_eq!((plain.label, plain.bar, plain.wash), (Paint::Muted, None, None));
        assert_eq!(Look::of(false, false, false, false, true).label, Paint::Subtle, "inherited is quieter than set");
        assert_eq!(Look::of(false, true, false, false, true).label, Paint::Fg, "a change lifts the label");
        assert_eq!(Look::of(false, false, true, false, false).label, Paint::Fg, "so does selection");
        assert_eq!(Look::of(false, true, true, true, false).label, Paint::Subtle, "disabled stays quiet");
    }

    #[test]
    fn a_problem_wins_over_a_change_and_selection_keeps_its_bar_colour_to_the_state() {
        let both = Look::of(true, true, false, false, false);
        assert_eq!(both.bar, Some(Paint::Danger(1.)));
        assert!(matches!(both.wash, Some(Paint::Danger(_))));
        let changed = Look::of(false, true, false, false, false);
        assert_eq!(changed.bar, Some(Paint::Caution(1.)));
        assert!(matches!(changed.wash, Some(Paint::Caution(a)) if a <= 0.06));
        let selected = Look::of(false, false, true, false, false);
        assert_eq!(selected.bar, Some(Paint::Accent(1.)));
        assert!(matches!(selected.wash, Some(Paint::Accent(a)) if (0.10..=0.14).contains(&a)));
        assert_eq!(Look::of(false, true, true, false, false).bar, Some(Paint::Caution(1.)), "the state bar outranks the selection's");
    }

    /// Every label ink a row uses holds WCAG AA (4.5:1) on the card, the sunken well, a hovered row and a changed row,
    /// in every theme.
    #[test]
    fn every_label_ink_is_aa_on_every_ground_a_row_sits_on() {
        let mut failures = Vec::new();
        for (id, p) in crate::theme::palettes() {
            for (base_name, base) in [("card", p.card), ("sunken", p.sunken), ("base", p.base)] {
                let grounds = [
                    ("plain", base),
                    ("hovered", over(p.hover, HOVER_ALPHA, base)),
                    ("changed", over(p.caution, super::CHANGED_WASH, base)),
                    ("problem", over(p.danger, super::PROBLEM_WASH, base)),
                ];
                for (ground_name, ground) in grounds {
                    for (ink_name, ink) in [("muted", Paint::Muted), ("subtle", Paint::Subtle)] {
                        let r = ratio(ink.of(p), ground);
                        if r < 4.5 {
                            failures.push(format!("{}: {ink_name} on {ground_name} {base_name} is {r:.2}:1", id.name()));
                        }
                    }
                }
                let selected = over(p.accent, super::SELECTED_WASH, base);
                let r = ratio(p.fg, selected);
                if r < 7. {
                    failures.push(format!("{}: fg on a selected row over {base_name} is {r:.2}:1", id.name()));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn a_flash_fades_from_its_peak_to_nothing_and_plays_once_per_pulse() {
        assert!((flash_alpha(std::time::Duration::ZERO) - FLASH_PEAK).abs() < 1e-6);
        assert!(flash_alpha(FLASH / 2) < FLASH_PEAK / 2.);
        assert_eq!(flash_alpha(FLASH), 0.);
        assert_eq!(flash_alpha(FLASH * 3), 0.);
        let row = gpui_kit::ElementId::from(("prop", 7usize));
        let mut flashes = Flashes::default();
        let first = flashes.start(&row, 1);
        assert_eq!(flashes.start(&row, 1), first, "the same pulse keeps its start");
        assert!(flashes.start(&row, 2) >= first, "a new pulse starts again");
        assert_eq!(flashes.0.len(), 1, "a row keeps one entry");
    }

    #[test]
    fn label_width_includes_both_insets_and_snaps_up_to_whole_pixels() {
        assert_eq!(LabelColumn::fit(100.).px(), 140.);
        assert_eq!(LabelColumn::fit(200.).px(), 220.);
        assert_eq!(LabelColumn::fit(200.2).px(), 221.);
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
