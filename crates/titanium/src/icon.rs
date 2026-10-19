//! The icon set both apps use. A closed enum, so screens can't reach for arbitrary glyphs.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon as KitIcon, Sizable};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Build,
    Check,
    ChevronDown,
    ChevronRight,
    Close,
    Folder,
    /// The app mark (Blackbird's bird; Apex swaps its own in later).
    Logo,
    Link,
    Upload,
    Star,
    Filter,
    Sun,
    Error,
    Info,
    Minus,
    Square,
    More,
    Play,
    Plus,
    Search,
    Warning,
    /// An update to download or install.
    Download,
    CircleCheck,
    CircleDashed,
    /// A program without an icon of its own.
    AppWindow,
    /// ↶ Undo a row's change; step back through history.
    Undo,
    /// ↷ Step forward through history again.
    Redo,
    /// ↑ Use the parent's value; move a row up.
    ArrowUp,
    /// ↓ Move a row down.
    ArrowDown,
    /// ◀ Copy a value leftwards (compare's take into the base).
    ArrowLeft,
    /// → Go to what a reference names.
    ArrowRight,
    /// ⊘ Disabled.
    Ban,
    /// ⏸ Pause playback.
    Pause,
    /// ⏮ One frame back.
    StepBack,
    /// ⏭ One frame on.
    StepForward,
    /// A view held on what it shows.
    Lock,
    /// A view following what's active.
    Unlock,
    /// ⤢ Give a pane the room.
    Maximize,
    /// Give the room back.
    Restore,
    /// ⧉ Into a window of its own.
    PopOut,
    /// A surface that draws nothing.
    EyeOff,
    /// A material.
    Material,
    /// ◉ The chosen one of a group (a radio menu item).
    Dot,
    /// Bring a tucked-away side pane back.
    PanelOpen,
}

impl Icon {
    fn name(self) -> IconName {
        match self {
            Icon::Build => IconName::ArrowUpFromLine,
            Icon::Check => IconName::Check,
            Icon::ChevronDown => IconName::ChevronDown,
            Icon::ChevronRight => IconName::ChevronRight,
            Icon::Close => IconName::X,
            Icon::Folder => IconName::Folder,
            Icon::Logo => IconName::Bird,
            Icon::Link => IconName::Link,
            Icon::Upload => IconName::Upload,
            Icon::Star => IconName::Star,
            Icon::Filter => IconName::Funnel,
            Icon::Sun => IconName::Sun,
            Icon::Error => IconName::CircleX,
            Icon::Info => IconName::Info,
            Icon::Minus => IconName::Minus,
            Icon::Square => IconName::Square,
            Icon::More => IconName::Ellipsis,
            Icon::Play => IconName::Play,
            Icon::Plus => IconName::Plus,
            Icon::Search => IconName::Search,
            Icon::Warning => IconName::TriangleAlert,
            Icon::Download => IconName::ArrowDown,
            Icon::CircleCheck => IconName::CircleCheck,
            Icon::CircleDashed => IconName::CircleDashed,
            Icon::AppWindow => IconName::AppWindow,
            Icon::Undo => IconName::Undo2,
            Icon::Redo => IconName::Redo2,
            Icon::ArrowUp => IconName::ArrowUp,
            Icon::ArrowDown => IconName::ArrowDown,
            Icon::ArrowLeft => IconName::ArrowLeft,
            Icon::ArrowRight => IconName::ArrowRight,
            Icon::Ban => IconName::Ban,
            Icon::Pause => IconName::Pause,
            Icon::StepBack => IconName::StepBack,
            Icon::StepForward => IconName::StepForward,
            Icon::Lock => IconName::Lock,
            Icon::Unlock => IconName::LockOpen,
            Icon::Maximize => IconName::Maximize2,
            Icon::Restore => IconName::Minimize2,
            Icon::PopOut => IconName::PictureInPicture2,
            Icon::EyeOff => IconName::EyeOff,
            Icon::Material => IconName::Palette,
            Icon::Dot => IconName::CircleDot,
            Icon::PanelOpen => IconName::PanelLeftOpen,
        }
    }

    pub(crate) fn kit(self) -> KitIcon {
        KitIcon::new(self.name())
    }

    pub(crate) fn xsmall(self) -> KitIcon {
        KitIcon::new(self.name()).xsmall()
    }

    pub(crate) fn large(self) -> KitIcon {
        KitIcon::new(self.name()).large()
    }

    pub(crate) fn small(self) -> KitIcon {
        KitIcon::new(self.name()).small()
    }
}
