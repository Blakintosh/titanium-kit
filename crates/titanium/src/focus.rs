//! Keyboard focus for Titanium's own controls (BB-WIN-04). Tab and Shift+Tab reach a control in reading order,
//! Enter and Space click it, and a ring shows while it has keyboard focus. A disabled control is skipped, as
//! Windows skips it.

use gpui_kit::{App, Context, ElementId, FocusHandle, InteractiveElement, KeyDownEvent, Styled, Subscription, Window};

use crate::theme::Theme;

/// The focus handle for the control `id`, kept across frames. It's a tab stop only while `enabled`. (GPUI reads
/// tab order from the tracked handle itself, not from the element's `tab_stop`.)
pub(crate) fn handle(id: &ElementId, enabled: bool, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone().tab_index(0).tab_stop(enabled)
}

/// Gives focus back to `home` whenever the control that had it goes away (Cancel, once the work has ended), so the
/// window's shortcuts keep working. `home` is a handle the window always draws. While a dialog is open, the dialog gets
/// it, so Esc and Tab still work there.
/// Hold on to the subscription for as long as the window lives.
///
/// The redraw is the point of having this here. GPUI doesn't draw again for a focus moved by its focus-lost
/// listeners, and goes by the last drawn frame to tell that focus was lost: a second control that vanished before
/// the next frame would leave the window with no focus and every shortcut dead.
#[must_use]
pub fn keep_focus<T: 'static>(home: &FocusHandle, window: &mut Window, cx: &mut Context<T>) -> Subscription {
    let home = home.clone();
    cx.on_focus_lost(window, move |_, window, cx| {
        if !crate::dialog_layer::focus_top(window, cx) {
            home.focus(window, cx);
        }
        window.defer(cx, |window, _| window.refresh());
    })
}

/// The end of a control's builder chain: the pane it is in scrolls to it when Tab reaches it, and assistive technology
/// is told whether it is disabled. A control without this can take focus, and Space, out of sight.
pub(crate) trait Control: gpui_kit::base::A11yDisabledExt {
    fn control(self, disabled: bool) -> Self::Output {
        self.a11y_disabled(disabled)
    }
}

impl<E: gpui_kit::base::A11yDisabledExt> Control for E {}

/// Match the initial, unmodified press of one of these keys. A focused control that acts here and also
/// handles clicks must ignore the keyboard click GPUI sends on release.
pub(crate) fn is_press(event: &KeyDownEvent, keys: &[&str]) -> bool {
    let k = &event.keystroke;
    !k.modifiers.modified() && !event.is_held && keys.contains(&k.key.as_str())
}

/// The focus ring: a 1 px border, transparent until the control has keyboard focus, then the accent. The border
/// is always there, so focusing never moves anything; a control with its own border just gets it recoloured.
pub(crate) trait FocusRing: Styled + InteractiveElement + Sized {
    fn focus_ring(self, cx: &App) -> Self {
        let accent = Theme::get(cx).palette.accent.hsla();
        self.border_1().border_color(gpui_kit::transparent_black()).focus_visible(move |s| s.border_color(accent))
    }
}

impl<E: Styled + InteractiveElement> FocusRing for E {}
