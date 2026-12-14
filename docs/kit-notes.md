# GPUI and GPUI Kit: notes from building on them

What the API index (`cargo xtask kit-index`, then `rg -i <word> rust/target/kit-index/`) can't tell you: behaviour
that cost real time to find. Versions: written against gpui-pre 0.3.9 and gpui-kit 0.7.3; the kit is now on gpui-kit 1.0.0 and official gpui 0.3.0, so a note about Kit's component layer may no longer apply. Each note says what happens, then what to do.

## Focus and keyboard

- **Tab order comes from the focus handle, not the element.** With an explicit `track_focus(&handle)`, the element's
  own `.tab_index()`/`.tab_stop()` are ignored; GPUI reads them from the handle. Set them there:
  `cx.focus_handle().tab_index(0).tab_stop(enabled)`. Titanium's `focus::handle` does this.
- **GPUI sends a keyboard click on release.** A focused element with `on_click` receives a keyboard click on
  releasing Enter or Space in gpui-pre 0.3.10. If a control acts on key-down, ignore `event.is_keyboard()` in
  its click handler (T-041, T-042). Keep both pointer clicks and accessibility actions. For a checkbox or radio
  button, use Space and let its parent handle Enter. The base kit's `Button` and Titanium's `ChromeButton` rely
  on the release. Chase's `key enter` sends only a press.
- **`.test_support()` before `.track_focus()`.** The observed wrapper only reports `focused` to Chase if it sees the
  `track_focus` call.
- **`.test_support()` changes the element's type when the feature is on** (`Observed<Stateful<Div>>`). A helper
  returning `Stateful<Div>` compiles in a plain build and fails only in the story build; return
  `impl Styled + ParentElement + StatefulInteractiveElement + IntoElement` instead.
- **Chase drops path segments that start with `view-`** (they look like GPUI's view ids), so an element id like
  `view-model` vanishes from `#…` selectors. Pick another id.
- **A focus "ring" made of a spread shadow fills transparent elements.** GPUI paints shadows as a filled shape behind
  the element. Use an always-present transparent 1 px border recoloured on `focus_visible` (`FocusRing`).
- **Kit's context menu has no keyboard trigger.** It opens on a right-click or long press only. Shift+F10 means
  remembering the row's bounds (`gpui_base::ElementExt::on_prepaint`) and dispatching a right-click there
  (`window.dispatch_event`, deferred).

## Tooltips

- **GPUI keeps the tooltip view while the pointer rests.** A pending show also keeps the builder from the frame
  that scheduled it. Replacing the builder on the next frame can leave a Pause tooltip over a Resume button.
  For a button with changing text, use `tooltip::live(&id, text, window)` on each render. The visible tooltip and
  Chase read the latest text from the same element state. The control keeps its id, focus and keyboard behavior.
  For a fixed hint, `tooltip::view` is enough.

## Menus

- **Anchor a submenu to its row in the current layout.** Entering a submenu can open a second submenu before the first
  has a measured width. Inherit the action context on creation so an absent context never requires reading a parent
  during its own update.

- **`AppMenuBar` only takes action-based `OwnedMenu`s.** Closure menus need their own bar (Titanium's `MenuBar`);
  copy its pattern: one state for which menu is open, `on_hover` switches while one is open.
- **An open `PopupMenu` passes Left/Right on** (`cx.propagate()`) when there's no submenu to enter or leave; catch
  `gpui_kit::base::actions::{SelectLeft, SelectRight}` on the bar.
- **Shortcut hints: give the item an action, not a custom element.** `PopupMenuItem::element` loses the accessible
  name. `.action(…)` keeps the name and Kit draws the action's real binding. On click the item's handler wins over
  the action, so nothing runs twice.
- **The binding a menu shows is the one registered last** for that action: register the preferred one last.
- **Set the popup's `action_context`** to the focus from before the menu opened. A popup opened by hovering from
  another menu otherwise resolves bindings against the dead popup and shows none.
- **`anchored()` and base's `Positioner` move a popup to fit the window but never shrink it.** The child is laid out
  before it is placed, so a menu taller than the window is pushed up over its trigger and still runs off the bottom.
  Cap its height from where it will open (the trigger's bounds from an earlier frame) and scroll the rest
  (`MenuView::room`). A capped flex column also squeezes its children (GPUI's `flex_shrink` defaults to 1): give the
  lines `flex_shrink_0`.
- **The wheel isn't stopped by a scroller,** at the ends of its range or anywhere else: a popup that scrolls must
  `on_scroll(.. cx.stop_propagation())` on its surface, or the list or view it is drawn over scrolls too. A
  `deferred` child (a submenu) is drawn without the scroller's clip, at its row's scrolled offset.

## Inputs and dialogs

- **Read pending edits on acceptance.** A primary action can run before a text field blurs. Call
  `ColorChooser::commit_pending` or `ScrubNumber::commit_typing` first. Keep the dialog open on error and show the
  reason. The number control returns the pending text to apply without scheduling a second change.

- **`InputState::set_value` emits no `Change`.** Subscribers won't hear it. `replace_all` keeps undo.
- **`clean_on_escape` always swallows Escape, even when empty,** so a dialog wouldn't close. Toggle it with the
  field's emptiness each render (`SearchField::clear_on_escape`).
- **Kit's dialog has no accessible name.** Name its body instead (Titanium's dialog body is `role:dialog "<title>"`).
- **Focus doesn't show which dialog is on top.** Code can focus something behind a modal, or a lower dialog's own
  handle, and stacked dialogs' handles are siblings, so neither `contains_focused` nor `window.focused` tells you whether a
  dialog is the top one. `close_dialog` closes the top. To close only your own dialog, read `overlay::top_dialog` right
  after `open_dialog` and compare it before closing (`tests/dialog_stack.rs`).
- **Keys bound in the `Input` context reach ancestors as actions, never as key presses.** GPUI dispatches every
  matching binding's action first and runs `on_key_down` only if they all propagated, so a wrapper's key handler
  misses Escape whenever something else (Root, a dialog) handles it. Catch them with `on_action` on the wrapper:
  `input::{Enter, Escape}` propagate after the input's own work; a single-line input has no handler for
  `MoveUp`/`MoveDown`/`MovePageUp`/`MovePageDown`, `IndentInline` (Tab) or `base::actions::{SelectUp, SelectDown}`
  (Shift+↑↓), so they bubble untouched (`cx.propagate()` in a Tab handler lets Root move focus on). `Delete` is
  consumed even with nothing to delete: see it first with `capture_action` (Titanium's `LineListEditor`).
- **A key press whose propagation stopped produces no text.** On Windows the WM_CHAR is never generated, and
  `dispatch_keystroke` (Chase) skips text input. A control that turns a typed character into typing
  (`ScrubNumber`) must put the character in the box itself.
- **Synthetic keystrokes don't move `window.modifiers()`.** Chase's `key shift-up` arrives with Shift on the
  keystroke but not in the window's modifier state. Read modifiers from the event, or from which action fired.
- **The input's focus ring wins over a border colour set on it** while focused. Pass `.focus_bordered(false)` to
  show a danger border on invalid text.
- **`Input::h` is its own method** (multi-line heights) and shadows `Styled::h`. Size a single-line input with
  `gpui_kit::Styled::h(input, …)`.
- **Clicking something that can't take focus doesn't blur the focused input.** No `Blur`, so "commit on focus loss"
  doesn't run for clicks on plain chrome; only another focusable (or Tab) moves focus.

## Layout, scrolling, splitters

- **`ResizablePanelGroup` reads its drag state when it paints.** A drag whose moves all land in one frame is
  dropped, and the stale state makes the next one work: drags alternate. Real mice give frames between moves;
  synthetic input must too (Chase's `drag` draws a frame per step).
- **A resize handle's grab band is a private 4 px either side** (`HANDLE_PADDING`). Widen it with your own bands
  driving `ResizableState::resize_panel` (`VerticalSplit`), anchored on the press, not the drag start.
- **GPUI starts a drag past a threshold**, and `on_drag`'s offset is from that first move, not the press.
- **`on_drag_move` fires in the capture phase for any move during the drag**, wherever the pointer is.
- **A press and its release can land in one frame** (Chase's `click`, a quick real click). A window-wide release
  listener registered in paint (`window.on_mouse_event`) after the press doesn't exist yet. Handle `on_mouse_up` on
  the element as well (`ScrubNumber`).
- **A `deferred` popup stays in its parent's dispatch path.** Keys typed in it bubble through the parent's key
  handlers (a swatch's Space would toggle its own picker), and the parent's handle `contains_focused` it. Check
  `focus.is_focused(window)` before acting on keys meant for the parent alone.
- **Protect content under floating controls.** A background, border or shadow alone lets clicks reach the pane
  below. Even a button's normal hitbox leaves that pane hovered. Use .occlude() on the visible surface to block
  presses and wheel events there. Leave the transparent gaps open, as BannerHost does.
- **Lists get no scrollbar by default.** `gpui_base::Scrollbar::vertical(&handle).mode(ScrollbarMode::Always)`
  takes a `UniformListScrollHandle`; the handle's `viewport_bounds`/`content_size` say whether it overflows.

## Windows and processes

- **Display and window bounds are logical (per-monitor DPI)**, and `PlatformDisplay` doesn't expose its scale.
  `visible_bounds()` is the work area.
- **`std::process::Command` on Windows inherits every inheritable handle**, not just the three std ones. A long-lived
  child keeps a parent's capture pipe open (`out=$(launcher)` hangs). Clear inheritance on your own std handles
  first (`winx::processes::keep_std_handles_private`).
- **Process ids are reused quickly.** Don't trust a pid-named file that may predate the process.

## Builds

- **Dev builds: `debug = "line-tables-only"` and opt-level 0 for the app crates** took a one-line app edit from about
  7.5 s to 2.8 s (dependencies stay at opt-level 2). Linking isn't the bottleneck: `rust-lld` made no difference.

## Drags between components

- **A drop listener takes the drag.** GPUI hands the drop to the topmost listening element under the pointer and clears the
  drag, so a tab's own drop (insert before it) wins over the dock's (what the pointer is over), and the dock sees only the
  rest. The drop gives the payload but not the pointer: read `window.mouse_position()`.
- **A drop outside every listener is `on_mouse_up_out` on the container, while the drag is still active.** The dock keeps
  the dragged pane from its `on_drag_move` (which fires wherever the pointer is) and floats it from the release.
- **`on_drag_move::<T>` fires for the whole window**, not just over the element: test the position against the element's
  bounds yourself, and anchor resizing on the press (the splitters do).
- **A drag's hover state outlives the drag** unless every release clears it; guard overlays with `cx.has_active_drag()`.
- **Cargo's `paths` override reaches the kit's own worktrees.** `J:\Github\.cargo\config.toml` swaps in the main checkout's
  crates for the same-named ones in a kit worktree, so a worktree's inter-crate edges (`titanium` to `winx`) build against
  the main checkout, and `cargo metadata` fails once a manifest differs. Run cargo from a folder outside `J:\Github` with a
  scratch `.cargo/config.toml` holding only `build-dir`, and `--manifest-path` at the worktree (and `cargo +1.100.0`, since
  the folder has no `rust-toolchain.toml`).
