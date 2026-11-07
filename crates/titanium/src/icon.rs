//! The icon set both apps use. A closed enum, so screens can't reach for arbitrary glyphs.

use gpui_kit::assets::IconName;
use gpui_kit::{App, Hsla, IntoElement, Pixels, RenderOnce, SharedString, StyleRefinement, Styled, Window, px, svg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Build,
    Check,
    ChevronDown,
    ChevronUp,
    ChevronRight,
    /// » Two chevrons: what a toolbar folded away behind (`OverflowToolbar`).
    ChevronsRight,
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
    /// Write the document to disk.
    Save,
    /// Copy the selection.
    Copy,
    /// Cut the selection (scissors).
    Cut,
    /// Paste the clipboard.
    Paste,
}

impl Icon {
    fn name(self) -> IconName {
        match self {
            Icon::Build => IconName::ArrowUpFromLine,
            Icon::Check => IconName::Check,
            Icon::ChevronDown => IconName::ChevronDown,
            Icon::ChevronUp => IconName::ChevronUp,
            Icon::ChevronRight => IconName::ChevronRight,
            Icon::ChevronsRight => IconName::ChevronsRight,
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
            Icon::Save => IconName::Save,
            Icon::Copy => IconName::Copy,
            Icon::Cut => IconName::Scissors,
            Icon::Paste => IconName::ClipboardPaste,
        }
    }

    /// At the surrounding text's size (or the size a control gives it).
    pub(crate) fn view(self) -> IconView {
        IconView::new(self.name().path())
    }

    /// 12 px.
    pub(crate) fn xsmall(self) -> IconView {
        IconView::new(self.name().path()).sized(px(12.))
    }

    /// 24 px.
    pub(crate) fn large(self) -> IconView {
        IconView::new(self.name().path()).sized(px(24.))
    }

    /// 14 px.
    pub(crate) fn small(self) -> IconView {
        IconView::new(self.name().path()).sized(px(14.))
    }
}

/// An icon drawn by Titanium: the glyph's SVG from the bundled icon set, tinted with the text colour (or its own), at a
/// fixed size or the surrounding text's.
#[derive(IntoElement)]
pub(crate) struct IconView {
    path: SharedString,
    size: Option<Pixels>,
    color: Option<Hsla>,
    style: StyleRefinement,
}

impl IconView {
    pub(crate) fn new(path: SharedString) -> Self {
        IconView { path, size: None, color: None, style: StyleRefinement::default() }
    }

    /// A raw glyph from the icon set by name, for the few that aren't in [`Icon`] (the caption buttons').
    pub(crate) fn named(name: IconName) -> Self {
        Self::new(name.path())
    }

    pub(crate) fn sized(mut self, size: Pixels) -> Self {
        self.size = Some(size);
        self
    }
}

impl Styled for IconView {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }

    fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl RenderOnce for IconView {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let text_size = window.text_style().font_size.to_pixels(window.rem_size());
        let color = self.color.unwrap_or(window.text_style().color);
        let has_size = self.style.size.width.is_some() || self.style.size.height.is_some();
        let mut icon = svg();
        *icon.style() = self.style;
        let icon = icon.flex_shrink_0().text_color(color);
        let icon = if has_size { icon } else { icon.size(text_size) };
        let icon = match self.size {
            Some(size) => icon.size(size),
            None => icon,
        };
        icon.path(self.path)
    }
}
