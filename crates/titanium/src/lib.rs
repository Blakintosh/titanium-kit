//! Titanium: the design system for Blackbird and Apex. See docs/rust/titanium.md.
//!
//! App code imports `titanium::prelude::*` and nothing from GPUI or GPUI Kit directly.

mod assets;
mod chase_hints;
mod tooltip;
pub mod button;
pub mod color;
pub mod controls;
pub mod dialog;
pub mod dock;
pub mod field;
pub mod flyout;
pub mod flow_list;
pub mod grid;
pub mod hscroll;
pub(crate) mod focus;
pub mod icon;
pub mod list;
pub mod mark;
pub mod notes;
pub mod note_strip;
pub mod note_picker;
pub mod lists;
pub mod logview;
pub mod media;
pub mod menu;
pub mod overflow_toolbar;
pub(crate) mod chrome_button;
pub(crate) mod dialog_layer;
pub(crate) mod elevation;
pub(crate) mod menu_view;
pub(crate) mod resize_handle;
pub(crate) mod textbox;
pub mod message;
pub mod palette;
pub mod plot;
pub mod picklist;
pub mod primitives;
pub mod shell;
pub mod stories_controls;
pub mod stories_lists;
pub mod story;
pub mod table;
pub mod theme;
pub mod tool_window;
pub mod titlebar_parts;
pub mod tokens;
pub mod key_capture;
pub mod mouse_capture;
pub mod reorder;
pub mod thumb_tile;
pub mod tree;
pub mod chips;
pub mod column_header;
pub mod stories_shell;
pub mod tabs;
pub mod props;
pub mod preview_parts;
pub mod loader_canvas;
pub mod holes;
pub mod slider;
pub mod spinbox;
pub mod splitter;
pub mod suggest_popup;
pub mod viewport_ui;
pub mod workspace;
pub mod stories_props;
pub mod stories_grid;

use gpui_kit::App;

/// Initialise GPUI's base layer and Titanium. Call once, before opening a window.
pub fn init(theme: theme::ThemeId, cx: &mut App) {
    gpui_kit::init(cx);
    // Titanium's own window root: its text face and colours on every window, then the dialog layer above them.
    theme::register_root(cx);
    dialog_layer::init(cx);
    // Public Sans (UI text, the four weights the kit sets) and Source Code Pro (data) are bundled (OFL), so text is
    // identical on every machine.
    let fonts = vec![
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/PublicSans-Regular.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/PublicSans-Medium.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/PublicSans-SemiBold.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/PublicSans-Bold.ttf").as_slice()),
        // Italic marks a preview tab and a stock asset: bundled, so it is the face's own italic and measures as drawn.
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/PublicSans-Italic.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/SourceCodePro-Regular.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/SourceCodePro-Medium.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/SourceCodePro-SemiBold.ttf").as_slice()),
    ];
    cx.text_system().add_fonts(fonts).ok();
    theme::Theme::set(theme, cx);
    theme::watch_tokens(cx);
    logview::bind_keys(cx);
    menu_view::bind_keys(cx);
}

/// Actions and key bindings, for the app's command catalogue.
pub mod actions {
    pub use gpui_kit::{Action, FocusHandle, Focusable, KeyBinding, actions};
    /// The `Action` derive expands to `gpui::` paths; keys.rs imports this alias. The clippy tier still bans
    /// GPUI's styling and element constructors wherever it's used.
    pub use gpui_kit::gpui;
    /// `.test_support()` on a hand-built element: it lists the element in Chase's tree with its role, label and state, which `role()` and `aria_label()` alone do not. For the
    /// few elements the kit has no component for (an icon tile with a picture), so they stay queryable by role.
    pub use gpui_kit::TestSupportExt;
    pub use crate::focus::keep_focus;
    /// A text field's own keys, which reach the field's ancestors as actions when the field doesn't use them (a
    /// filter's Esc and ↓, a form walking its rows): catch them with `KeyScope::on_action`.
    pub use gpui_kit::base::input::{Enter as InputEnter, Escape as InputEscape, MoveDown as InputMoveDown, MoveUp as InputMoveUp};
    /// A text field's own Ctrl+Z / Ctrl+Y: a view whose undo comes first catches them with `KeyScope::capture_action`.
    pub use gpui_kit::base::input::{Redo as InputRedo, Undo as InputUndo};
    /// A text field's own Tab and Shift+Tab (it takes them before any key handler above it sees them): a view that
    /// walks its own cells catches them with `KeyScope::capture_action`.
    pub use gpui_kit::base::input::{IndentInline as InputTab, OutdentInline as InputTabBack};
}

/// Opening dialogs and the palette over a window.
pub mod overlay {
    pub use crate::dialog::{DialogId, close as close_dialog, confirm, is_open as is_dialog_open, message, open as open_dialog, top as top_dialog};
    pub use crate::palette::{open as open_palette, open_with as open_palette_with};
    pub use crate::tool_window::{clamp_origin, open_splash_window, open_tool_window, open_tool_window_at, origin_of};
}

pub mod prelude {
    pub use crate::button::{Button, ButtonKind, IconButton};
    pub use crate::controls::{Badge, Checkbox, Dot, EmptyState, FilterChip, Kbd, ProgressLine, Radio, Segmented, StatusPill};
    pub use crate::dialog::{DialogSpec, Field, Verb};
    pub use crate::lists::{Banner, CheckRow, CheckStatus, Glyph, ItemDrag, ItemDrop, ListRow, item_drag};
    pub use crate::thumb_tile::{ThumbTile, TileTone, tile_cell};
    pub use crate::key_capture::{KeyCapture, KeyCaptureEvent};
    pub use crate::mouse_capture::{MouseButtonKind, MouseCapture, MouseCaptureEvent, MouseChord};
    pub use crate::reorder::{ReorderDrag, ReorderPlacement, ReorderRow, apply_reorder, end_target, outside_end_runs, placement_target};
    pub use crate::media::{AreaHeight, DropZone, TextArea, TextAreaState, ThumbSize, Thumbnail, SaveType, pick_files, pick_folder, pick_save_path, pick_save_typed, text_area};
    pub use crate::tool_window::ToolShell;
    pub use crate::flyout::FlyoutButton;
    pub use crate::field::{SearchField, TextField, TextInput, TextInputEvent, text_input};
    pub use crate::suggest_popup::{SuggestAnchor, SuggestEntry, SuggestPopup, hang};
    pub use crate::icon::Icon;
    pub use crate::flow_list::{FlowList, FlowListState};
    pub use crate::grid::{CellFill, CellMark, DataGrid, GridState};
    pub use crate::hscroll::{HScroll, HScrollBar};
    pub use crate::list::{ListHeight, RowHeight, VirtualList, rows_per_page};
    pub use crate::logview::{LogMark, LogPlace, LogSource, LogTone, LogView};
    pub use crate::menu::{MenuBar, MenuBarState, MenuButton, MenuEntry, MenuKeys, MenuPoint, SplitButton};
    pub use crate::palette::{PaletteItem, PaletteMode, PaletteSource};
    pub use crate::plot::{Plot, PlotDot, PlotLine, PlotMouse, PlotMouseKind, PlotTone};
    pub use crate::overflow_toolbar::OverflowToolbar;
    pub use crate::picklist::{PickItem, PickList, PickListEvent};
    pub use crate::primitives::{Align, Justify, KeyScope, Measured, Stack, VerticalDivider, measured, cached_grow, cached_view, divider, divider_vertical, hstack, key_scope, pane_header, panel, spacer, text, vstack};
    pub use crate::shell::{Borders, Card, SeamHandle, StatusBar, StatusField, TitleBar, Toolbar, VerticalSplit, WindowPlacement, placement, window_options};
    pub use crate::titlebar_parts::{DropOverlay, SearchTrigger, ToolButton, UpdateChip};
    pub use crate::theme::{Border, Fg, Intent, Surface, Theme, ThemeId};
    pub use crate::tokens::{ControlSize, Radius, Space, Text, Width};
    pub use crate::tree::{Cell, Columns, INDENT, TreeEvent, TreeGroup, TreeNode, TreeRow, TreeSource, TreeTable, focus_tree};
    pub use crate::tree::has_focus as tree_has_focus;
    pub use crate::chips::{Chip, ChipEvent, ChipSearchField};
    pub use crate::tabs::{Tab, TabDrag, TabEvent, TabStrip, middle_trim};
    pub use crate::dock::{Dock, DockEvent, DockLayout, DockPlacement, DockSnapshot, Home, Pane, PaneHandle, pane};
    pub use crate::theme::Kind;
    pub use crate::splitter::{CollapsedPane, Edge, SizedPane, Splitter};
    pub use crate::column_header::{ColumnHeader, clamp_width as clamp_column_width};
    pub use crate::slider::{Slider, SliderChange, SliderMark, SliderMarks};
    pub use crate::spinbox::{SpinBox, SpinEvent, SpinRules};
    pub use crate::viewport_ui::{OverlayChip, OverlayGroup, OverlayStatus, OverlayText, ViewportFrame};
    pub use crate::loader_canvas::{LoaderCanvas, LoaderColors, LoaderMotif};
    pub use crate::props::{
        Browse, CardRow, FieldGroup, FlagCell, FlagGrid, SectionCard, SectionEdge, SectionSlice, Completer, CompleterEvent, CompleterRules, MatchMode, ChoiceEvent, ChoiceField, ChoiceOption, ChooserEvent, ChooserSlider, ColorChooser, HslEvent, ColorEvent, ColorSwatch, RecentColors, Hsl, Hsv255, SwatchEvent, SwatchRow, Hsv, PathEvent, PathField, Slot, SlotEvent, SlotList, SuggestEvent, SuggestField, SuggestSource, Suggested, KeyMatrix, LabelColumn, LineItem, LineListEditor,
        ItemCheck, ItemChecker, ItemEditor, LineListEvent, LineListOpen, LineSummary, LineSummaryEvent, MatrixCell, MatrixCellState, PropertyRow, SectionHeading, FormSubheading, RailItem, CollapsibleHeader, RecordAction, RecordColumn, RecordKey, RecordRow, RecordTable, RefEvent, RefField, RefQuery, RefSource, RefSuggestion, Ladder, Scrub, ScrubEvent, ScrubNumber, ScrubSpeed, ladder_value,
    };
    pub use gpui_kit::{
        AnyElement, App, AppContext, ClipboardItem, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render, SharedString,
        ScrollStrategy, Subscription, Task,
        UniformListScrollHandle, WeakEntity, Window, WindowOptions,
    };
}

/// Re-exports the app shell needs to start GPUI. Kept separate from the prelude on purpose.
pub mod app {
    pub use crate::mark::{MarkArt, MarkSize, has_app_mark, mark as app_mark, mark_at as app_mark_at, set_app_mark, set_app_mark_themed};
    pub use gpui_kit::open_window;

    /// Asks Windows for one folder (the native picker). Resolves to `None` when the user cancels; an error when
    /// the picker couldn't open, with the reason.
    pub fn pick_folder(
        prompt: gpui_kit::SharedString,
        cx: &gpui_kit::App,
    ) -> impl std::future::Future<Output = Result<Option<std::path::PathBuf>, String>> + use<> {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt),
        });
        async move {
            match rx.await {
                Ok(Ok(paths)) => Ok(paths.and_then(|p| p.into_iter().next())),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            }
        }
    }

    /// The GPUI application with Titanium's assets (icons).
    pub fn application() -> gpui_kit::Application {
        gpui_kit::application().with_assets(crate::assets::Assets)
    }

    /// The native file picker for one file. Resolves to None when the user cancels or the picker fails.
    pub fn pick_file(
        prompt: gpui_kit::SharedString,
        cx: &gpui_kit::App,
    ) -> impl std::future::Future<Output = Option<std::path::PathBuf>> + use<> {
        let picked = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt),
        });
        async move { picked.await.ok()?.ok()??.into_iter().next() }
    }
}
