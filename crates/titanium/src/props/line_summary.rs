//! `LineSummary`: a line list in a table cell, as a one-line summary button that opens the whole list in a popup.

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::Escape;
use crate::textbox::WellExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window, div, px,
};

use super::line_list::LineListEditor;
use super::popup;
use crate::theme::Theme;
use crate::tokens::Text;

/// How wide the popup is: a list of lines, or of pairs (two columns).
const WIDTH: f32 = 360.;
const PAIR_WIDTH: f32 = 520.;
/// The summary button's height inside a 30 px cell.
const HEIGHT: f32 = 24.;

/// The popup opened or closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineSummaryEvent {
    Opened,
    Closed,
}

/// A line list for a table cell: a one-line summary ("3 tags") in mono that, clicked (or with Enter or Space), opens
/// the full list in a light-dismiss popup below it (360 px wide, 520 for pairs) with the keyboard on its first item.
/// Closing the popup puts the keyboard back on the summary. The popup closes when the cell scrolls away, when the
/// window loses focus and on a click outside it. The summary's tooltip lists the items one per line.
///
/// # Use when
/// A line list in a cell of a table.
/// # Don't use when
/// A line list in a form row, which has room for the whole list: use `LineListEditor`.
pub struct LineSummary {
    editor: Entity<LineListEditor>,
    pairs: bool,
    text: SharedString,
    tip: SharedString,
    open: bool,
    disabled: Option<SharedString>,
    inherited: bool,
    focus: FocusHandle,
    bounds: Bounds<Pixels>,
    opened_at: Option<gpui_kit::Point<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<LineSummaryEvent> for LineSummary {}

impl Focusable for LineSummary {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl LineSummary {
    pub fn new(editor: Entity<LineListEditor>, pairs: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if !window.is_window_active() {
                this.close(false, window, cx);
            }
        })];
        LineSummary {
            editor,
            pairs,
            text: SharedString::default(),
            tip: SharedString::default(),
            open: false,
            disabled: None,
            inherited: false,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            bounds: Bounds::default(),
            opened_at: None,
            _subscriptions: subscriptions,
        }
    }

    /// The list the popup shows.
    pub fn editor(&self) -> &Entity<LineListEditor> {
        &self.editor
    }

    /// What the button says ("3 tags") and its tooltip (the items, one per line).
    pub fn set_summary(&mut self, text: impl Into<SharedString>, tip: impl Into<SharedString>, cx: &mut Context<Self>) {
        let (text, tip) = (text.into(), tip.into());
        if self.text != text || self.tip != tip {
            self.text = text;
            self.tip = tip;
            cx.notify();
        }
    }

    pub fn set_inherited(&mut self, inherited: bool, cx: &mut Context<Self>) {
        if self.inherited != inherited {
            self.inherited = inherited;
            cx.notify();
        }
    }

    pub fn set_disabled(&mut self, reason: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        if reason.is_some() {
            self.close(false, window, cx);
        }
        self.disabled = reason;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The keyboard is on the summary or in the popup's list.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window) || (self.open && self.editor.read(cx).has_focus(window, cx))
    }

    /// Opens the list with the keyboard on its first item.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open || self.disabled.is_some() {
            return;
        }
        self.open = true;
        self.opened_at = Some(self.bounds.origin);
        // The list is drawn first (it is a child of the popup); the keyboard goes in once it is.
        let editor = self.editor.clone();
        window.defer(cx, move |window, cx| editor.update(cx, |e, cx| e.focus_first(window, cx)));
        cx.emit(LineSummaryEvent::Opened);
        cx.notify();
    }

    /// Closes the list; `refocus` puts the keyboard back on the summary.
    pub fn close(&mut self, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.opened_at = None;
        if refocus {
            self.focus.focus(window, cx);
        }
        cx.emit(LineSummaryEvent::Closed);
        cx.notify();
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.close(true, window, cx);
        } else {
            self.open(window, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if k.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        if matches!(k.key.as_str(), "enter" | "space") {
            cx.stop_propagation();
            self.toggle(window, cx);
        }
    }
}

impl Render for LineSummary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette;
        let entity = cx.entity();
        let (size, line, _, face) = Text::Mono.metrics();
        let focused = self.focus.is_focused(window);
        let enabled = self.disabled.is_none();
        let mut button = div()
            .id("line-summary")
            .role(Role::Button)
            .aria_label(self.text.clone())
            .test_support()
            .track_focus(&self.focus)
            .h(px(HEIGHT))
            .w_full()
            .px(px(8.))
            .flex()
            .items_center()
            .well(crate::textbox::Well { ghost: false, ring: focused, live: enabled, dim: false }, cx)
            .when(focused, |d| d.border_color(p.accent.hsla()))
            .font_family(face.family())
            .text_size(size)
            .line_height(line)
            .text_color(if self.inherited { p.subtle.hsla() } else { p.fg.hsla() })
            .tooltip(super::tip(self.disabled.clone().unwrap_or_else(|| self.tip.clone())))
            .child(div().truncate().child(self.text.clone()));
        if enabled {
            button = button.cursor_pointer().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.focus.focus(window, cx);
                    this.toggle(window, cx);
                }),
            );
        }

        let mut wrap = div()
            .id("line-summary-cell")
            .relative()
            .w_full()
            .on_key_down(cx.listener(Self::key_down))
            .on_prepaint(move |bounds, window, cx| {
                entity.update(cx, |this, cx| {
                    this.bounds = bounds;
                    // The cell scrolled away from under the open list: it would hang detached, so it closes.
                    if let Some(at) = this.opened_at
                        && ((at.x - bounds.origin.x).abs() > px(0.5) || (at.y - bounds.origin.y).abs() > px(0.5))
                    {
                        let entity = cx.entity();
                        window.defer(cx, move |window, cx| entity.update(cx, |this, cx| this.close(false, window, cx)));
                    }
                })
            })
            .child(button);
        if self.open {
            let width = if self.pairs { PAIR_WIDTH } else { WIDTH };
            let card = popup::card(cx)
                .id("line-popup")
                .role(Role::Dialog)
                .aria_label("Items")
                .test_support()
                .w(px(width))
                .px(px(8.))
                .py(px(6.))
                .on_action(cx.listener(|this, _: &Escape, window, cx| this.close(true, window, cx)))
                .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    // The summary toggles the list itself; an item's suggestion list is part of the list.
                    if !this.bounds.contains(&event.position) && !this.editor.read(cx).has_open_list(cx) {
                        let nothing_else_has_it = window.focused(cx).is_none();
                        this.close(nothing_else_has_it, window, cx);
                    }
                }))
                .child(self.editor.clone());
            wrap = wrap.child(popup::below(card));
        }
        wrap
    }
}
