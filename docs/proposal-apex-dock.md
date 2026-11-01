# Apex's preview on `titanium::dock` (step 5, part 1)

Status: **built and checked, held** on Apex branch `feat/dock-panes` (`e49f17d`, on kit `dfed543` with `Pane::tab_bar`). The owner asked for it to land once their `editor/render.rs` work is committed; the branch never touches that file, so it merges cleanly then (`git merge --ff-only feat/dock-panes` while `feat/rust-phase0` is still at `68711ba`, else a plain merge).

## What changed

The preview (`preview::Hub`'s `DockView`) is a `titanium::dock` pane, `PreviewPane` (`preview/dock_pane.rs`):

- **The right column's dock.** The hub owns a hole dock (`DockOptions { holes: true, .. }`) holding the pane. The
  column draws the dock's area where it drew `DockView` (`preview::docked`), in a slot as high as the preview draws
  itself (`dock::docked_height`; the dock fills whatever room it is given). The pane is holed (the viewport shows
  through) and has no tab strip (`Pane::tab_bar`: `DockView` is its own header).
- **The pop-out is the dock's floating window** (AP-PREV-55): `float_size` is the saved size, else 980×660;
  `float_min` 360×260; the window opens where it was (`hole_tool_window_options`, the (x + 60, y + 12) rule).
  `float_opened` makes it owned by the main window and titles it; `float_wrap` puts the main window's shortcuts
  (`Workbench` scope, `run_in_main`), the Ctrl+Tab walk's end and the saving of its place around it. Ctrl+Shift+O and
  ⧉ call `Dock::float_rect` / `Dock::dock`. Closing the window closes the pane; its `on_removed` docks it again
  unless Apex is closing.
- **Not changed.** `chrome/layout.rs` (the column widths, AP-SHELL-24 to -28, AP-SET-10), the preview/Inspector
  splitter and corner grip (AP-PREV-57), the compact xanim preview (AP-PREV-58), and `editor/render.rs` (untouched,
  so the owner's uncommitted edits there were never in the way).

## How it was checked

- Apex's tests: 502 of 502. Clippy clean.
- Chase, on the change and on `feat/rust-phase0` without it: every smoke scenario and the preview scenarios
  (`ap-prev-dock`, `ap-anim-popout`, `ap-prev-chrome`, `ap-prev-state.sh`, `ap-prev-recoil.sh`) pass.
  `ap-tbl-table-flows`, `ap-anim-xanim-editor` (an anim frame count) and `ap-prev-env.sh` (the Frame chip's
  framing) fail identically without the change.
- Screens: the docked preview of a model and of a material are pixel-identical to before (the only differing pixels
  are the dev build's folder name). The pop-out is identical but for its title text, which is the dock's tool-window
  caption size rather than the old body size.
- Found and fixed on the way: the pane must stretch across the column (`vstack`, not `hstack`); the dock focuses
  the pane it shows, so the pane draws a key scope inside the workbench's; and the hub must not read the workbench
  while a shortcut is running in it (Ctrl+Shift+O crashed until the main window was looked up after the update).

## What the dock gives Apex next

The Inspector, the Explorer and the editor tabs can join the same dock as panes when wanted (tabbed together,
split, floated), with homes remembered; nothing in Apex does that yet.
