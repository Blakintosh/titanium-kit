//! Stories: every component in every state, rendered by `titanium-story` and snapshotted per theme.

use gpui_kit::{AnyElement, App, Window};

/// A named render of one component state.
pub struct Story {
    pub name: &'static str,
    pub render: fn(&mut Window, &mut App) -> AnyElement,
}

pub type Stories = Vec<Story>;

/// All of Titanium's own stories.
pub fn all() -> Stories {
    let mut all = crate::button::stories();
    all.extend(crate::table::stories());
    all.extend(crate::stories_controls::stories());
    all.extend(crate::titlebar_parts::stories());
    all.extend(crate::list::stories());
    all.extend(crate::picklist::stories());
    all.extend(crate::flow_list::stories());
    all.extend(crate::stories_lists::stories());
    all.extend(crate::stories_shell::stories());
    all.extend(crate::dock::stories());
    all.extend(crate::stories_props::stories());
    all.extend(crate::props::form_stories());
    all.extend(crate::stories_grid::stories());
    all.extend(crate::viewport_ui::stories());
    all.extend(crate::loader_canvas::stories());
    all.extend(crate::note_strip::stories());
    all.extend(crate::suggest_popup::stories());
    all.extend(crate::menu::stories());
    all.extend(crate::icon::stories());
    all.extend(crate::palette::stories());
    all.extend(crate::reorder::stories());
    all.extend(crate::mouse_capture::stories());
    all
}
