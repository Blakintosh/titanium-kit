//! The scales. App code names a token; only Titanium turns it into a length.

use gpui_kit::{FontWeight, Pixels, px};

/// Spacing on a 4 px rhythm. Use for gaps and padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    S0,
    S0_5,
    S1,
    S1_5,
    S2,
    S2_5,
    S3,
    S4,
    S5,
    S6,
    S8,
    S10,
}

impl Space {
    pub(crate) fn px(self) -> Pixels {
        px(match self {
            Space::S0 => 0.,
            Space::S0_5 => 2.,
            Space::S1 => 4.,
            Space::S1_5 => 6.,
            Space::S2 => 8.,
            Space::S2_5 => 10.,
            Space::S3 => 12.,
            Space::S4 => 16.,
            Space::S5 => 20.,
            Space::S6 => 24.,
            Space::S8 => 32.,
            Space::S10 => 40.,
        })
    }
}

/// Corner radii by role: square panes, cards, menus and dialogs; 2 px on the controls a hand presses.
///
/// Titanium is sharp: panes meet at hairlines rather than floating as rounded cards, and only controls keep a
/// softening, so they still read as things to press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radius {
    /// 2 px: chips, kbd.
    Xs,
    /// 2 px: inputs, buttons.
    Sm,
    /// 0: menus, popovers.
    Md,
    /// 0: dialogs.
    Lg,
    /// 0: the content card.
    Xl,
    /// Round: a switch's and a slider's track and knob, a resize grip and a colour picker's handle. Never a dot or a pill.
    Full,
}

impl Radius {
    /// The radius in px, for an app's own checks of the scale.
    pub fn value(self) -> f32 {
        self.px().into()
    }

    pub(crate) fn px(self) -> Pixels {
        px(match self {
            Radius::Xs => 2.,
            Radius::Sm => 2.,
            Radius::Md => 0.,
            Radius::Lg => 0.,
            Radius::Xl => 0.,
            Radius::Full => 9999.,
        })
    }
}

/// Control heights. The hit area is never below 24 × 24.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlSize {
    Compact,
    #[default]
    Default,
    Large,
}

impl ControlSize {
    /// The control's height in px.
    pub fn height_px(self) -> f32 {
        self.height().into()
    }

    pub(crate) fn height(self) -> Pixels {
        px(match self {
            ControlSize::Compact => 24.,
            ControlSize::Default => 28.,
            ControlSize::Large => 32.,
        })
    }

    pub(crate) fn pad_x(self) -> Pixels {
        px(match self {
            ControlSize::Compact => 8.,
            ControlSize::Default => 10.,
            ControlSize::Large => 14.,
        })
    }

    pub(crate) fn text(self) -> Text {
        match self {
            ControlSize::Compact => Text::Caption,
            ControlSize::Default | ControlSize::Large => Text::Body,
        }
    }
}

/// Text styles: size / line height / weight, and the face they use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Micro,
    Caption,
    Body,
    BodyStrong,
    Subhead,
    /// 14.5 semibold: a form's category heading.
    SectionHeading,
    /// 10.5 medium mono: a small group label inside a category (FormSubheading shows it uppercase).
    Overline,
    /// Dialog titles. Sora.
    Title,
    /// Empty states. Sora.
    Display,
    Mono,
    MonoSmall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    Ui,
    Display,
    Mono,
}

impl Text {
    pub(crate) fn metrics(self) -> (Pixels, Pixels, FontWeight, Face) {
        let (size, line, weight, face) = match self {
            Text::Micro => (12., 16., FontWeight::NORMAL, Face::Ui),
            Text::Caption => (13., 18., FontWeight::NORMAL, Face::Ui),
            // 14/20: Barlow is narrow with a short x-height, so it reads a size smaller than Segoe did at 13.
            Text::Body => (14., 20., FontWeight::NORMAL, Face::Ui),
            Text::BodyStrong => (14., 20., FontWeight::SEMIBOLD, Face::Ui),
            Text::Subhead => (15., 20., FontWeight::MEDIUM, Face::Ui),
            Text::SectionHeading => (14.5, 20., FontWeight::SEMIBOLD, Face::Ui),
            // SemiBold, as Datum's mono labels and overlines are.
            Text::Overline => (10.5, 14., FontWeight::SEMIBOLD, Face::Mono),
            Text::Title => (19., 26., FontWeight::SEMIBOLD, Face::Display),
            Text::Display => (22., 30., FontWeight::SEMIBOLD, Face::Display),
            Text::Mono => (12.5, 20., FontWeight::NORMAL, Face::Mono),
            Text::MonoSmall => (12., 16., FontWeight::NORMAL, Face::Mono),
        };
        (px(size), px(line), weight, face)
    }
}

impl Text {
    /// The font family this style uses.
    pub fn family(self) -> &'static str {
        self.metrics().3.family()
    }

    /// The font size in px.
    pub fn size_px(self) -> f32 {
        self.metrics().0.into()
    }

    /// The line height in px.
    pub fn line_px(self) -> f32 {
        self.metrics().1.into()
    }
}

impl Face {
    /// Font families. Barlow and Lilex are bundled (`init`); Sora will be once a TTF is added, and until then the
    /// Segoe fallback applies.
    pub(crate) fn family(self) -> &'static str {
        match self {
            Face::Ui => "Barlow",
            // Sora once a TTF is bundled; until then the matching Segoe display optical size.
            Face::Display => "Segoe UI Variable Display",
            Face::Mono => "Lilex",
        }
    }
}

/// Fixed widths for fields, pickers, dialogs and the steps column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    FieldShort,
    FieldMedium,
    Picker380,
    Picker430,
    /// 430: the width Apex's dialogs open at (see `dialog::set_default_width`).
    Dialog430,
    Dialog480,
    Dialog560,
    /// The only wide dialog (Publish); listed in xtask/lint/exceptions.toml.
    Wide,
    StepsColumn,
    /// A row's trailing icon button (24 px hit area plus its gap), reserved even when the button is hidden.
    IconSlot,
    /// 320: a side column in a tool window or the Publish dialog (Export2Rust output, Workshop images).
    Aside,
    /// 300: a window's side pane at its default width (Apex's Explorer, Inspector). Resizable panes persist their own.
    Sidebar,
    /// 72: a narrow value column of a list row (a count, a storage word).
    Column72,
    /// 96: a value column of a list row (a length, a zone count).
    Column96,
    /// 56: the notetracks table's Frame column.
    Column56,
    /// 128: the notetracks table's Action column.
    Column128,
    /// 120: the notetracks table's Bone column.
    Column120,
    /// 212: the form's section rail (the list of categories beside the form).
    SectionRail,
}

impl Width {
    pub fn px(self) -> f32 {
        match self {
            Width::FieldShort => 160.,
            Width::FieldMedium => 260.,
            Width::Picker380 => 380.,
            Width::Picker430 => 430.,
            Width::Dialog430 => 430.,
            Width::Dialog480 => 480.,
            Width::Dialog560 => 560.,
            Width::Wide => 960.,
            Width::StepsColumn => 300.,
            Width::IconSlot => 28.,
            Width::Aside => 320.,
            Width::Sidebar => 300.,
            Width::Column72 => 72.,
            Width::Column96 => 96.,
            Width::Column56 => 56.,
            Width::Column128 => 128.,
            Width::Column120 => 120.,
            Width::SectionRail => 212.,
        }
    }
}

/// Motion: one entrance for every dialog, palette, flyout and popover, so they all feel like the same app.
///
/// Open is 160 ms on a strong ease-out: opacity 0 to 1 and a 6 px rise into place. Nothing overshoots. GPUI has no
/// element transform, so there is no scale (the mock's 0.97 to 1), and an element that is removed when it closes
/// can't play a close; Kit's dialog also closes at once. The constants for both are here so they can be applied if
/// either limit goes.
pub mod motion {
    use std::time::Duration;

    use gpui_kit::{Animation, AnimationExt as _, AnimationElement, ElementId, IntoElement, Styled, px};

    /// Opening: 160 ms.
    pub const OPEN: Duration = Duration::from_millis(160);
    /// Closing: 110 ms, ease-in, opacity 1 to 0 and scale 1 to 0.98. Not played yet (see the module note).
    pub const CLOSE: Duration = Duration::from_millis(110);
    /// The open curve, cubic-bezier(0.23, 1, 0.32, 1).
    pub const OPEN_CURVE: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);
    /// How far below its resting place a surface starts, in px.
    pub const RISE_PX: f32 = 6.0;
    /// The scale an opening surface starts at. Needs element transforms, which GPUI lacks.
    pub const OPEN_SCALE: f32 = 0.97;
    /// The scale a closing surface ends at. Needs a close animation and transforms.
    pub const CLOSE_SCALE: f32 = 0.98;

    /// The open curve as a function of progress 0..1.
    pub fn open_easing() -> impl Fn(f32) -> f32 + 'static {
        let (x1, y1, x2, y2) = OPEN_CURVE;
        gpui_kit::base::animation::cubic_bezier(x1, y1, x2, y2)
    }

    /// Follows the Windows "Animation effects" setting: with it off, everything appears at once. Call when a surface
    /// is about to open; the check is one cheap system call.
    pub fn sync(cx: &mut gpui_kit::App) {
        cx.set_reduce_motion(!winx::accessibility::animations_enabled());
    }

    /// Wraps a popover's surface in the shared entrance: fades in and rises into place. `id` must differ per surface.
    pub fn enter<E: IntoElement + Styled + 'static>(id: impl Into<ElementId>, surface: E) -> AnimationElement<E> {
        surface.with_animation(id, Animation::new(OPEN).with_easing(open_easing()), |surface, t| {
            surface.relative().top(px(RISE_PX * (1.0 - t))).opacity(t)
        })
    }
}
