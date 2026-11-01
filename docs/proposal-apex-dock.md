# Proposal: Apex's panes on `titanium::dock` (step 5, part 1)

Status: **waiting on the owner**. The kit side is done (kit `5dcb4be`); the Apex change isn't started. Two things stop
it from landing without you:

1. **Your uncommitted work.** The right column (the docked preview over the Inspector) is drawn in
   `rust/crates/apex/src/editor/render.rs`, which has your uncommitted edits on `feat/rust-phase0`. Changing it means
   staging your work with mine, or a branch that can't merge until yours is committed.
2. **Verified behaviour changes.** The column's widths and the preview's height follow verified rows (AP-SHELL-24 to
   -28, AP-SET-10, AP-PREV-55 to -58). Moving them onto a dock changes some of them, which is a product call.

## What Apex has now

- `chrome/layout.rs`: the pure arithmetic of 0.4.4's `MainWindow.ApplyLayout`. Explorer | editor | right column, the
  editor kept at 420 px, the right column shrinking first, the Preview layout capping the editor at 760.
- The preview is one view (`preview::Hub::dock`) shown either in the active editor's right column, above that
  editor's Inspector with a hairline splitter (`docked`), or in its own window (`preview/window.rs`, AP-PREV-55:
  980 × 660, at least 360 × 260, owned by the main window, the main window's shortcuts routed to it, its placement
  saved, closing it docks the preview again). An xanim's editor holds its preview compactly (AP-PREV-58).

## Recommendation

Keep `layout.rs` for the window's columns (Explorer, editor, right column widths); put the right column's contents on
the dock.

- **The column is a `Dock` in a hole window** (`Dock::with_options(DockOptions { holes: true, .. })`; Apex's main
  window is already a hole window). Its panes: **Preview** (`Pane::holed` → true; it draws the viewport) and
  **Inspector**, split top over bottom. The split's size replaces `preview::drag_height` (AP-PREV-57); the dock's
  `DockEvent::Changed` saves it.
- **The pop-out is the dock's floating window.** `float_size` (980, 660), `float_min` (360, 260); `float_opened`
  makes it owned by the main window (`winx::app_window::set_owner`, as `window.rs` does); `float_wrap` puts the
  `Workbench` key scope and `run_in_main` around it (AP-SHELL-31). Closing it docks the preview again: Apex calls
  `Dock::dock` from the window's close (the kit closes floating panes on close by default; Apex wants AP-PREV-55's
  behaviour, so the hub keeps listening to `popout_closed`).
- **Inspector-only and preview-only cases** (AP-SHELL-26 `right_contents`) become `Dock::close` / `Dock::show` of
  the Preview pane, so the Inspector takes the column when the preview floats or is off.
- **Per editor.** The Inspector is per editor tab and the preview is shared. The dock lives in the workbench (one per
  window), and switching tabs swaps the Inspector pane's view (the pane holds the active editor's inspector), so
  the dock's layout is the window's, as the column's width already is.
- **What you'd gain:** the preview and Inspector rearranged, tabbed together or floated like any other pane, and
  Lidar and Apex on one dock.
- **What changes in verified rows:** AP-PREV-57 (the height becomes the dock split's), AP-PREV-55 (the window's title
  bar and frame become the dock's floating window), AP-SHELL-27 (the hairline becomes Titanium's resize handle).
  AP-SHELL-24/-25/-28 and AP-SET-10 stay with `layout.rs`.

## To go ahead

Commit or shelve the work in `editor/render.rs`, then say go. The change is made on a branch from
`feat/rust-phase0` and lands with `check.sh` green, the affected rows re-verified with chase, and before/after sweeps
of the preview states compared with `chase review`.
