# Hand-over: Lidar's dock onto `titanium::dock`

A proposal for Lidar's loop. Nothing in Lidar has changed; this is what the move would take. Kit side: `titanium::dock`
(kit `3cdea3c` and the commit adding `dock_with`, `dock_beside`, `dock_to_edge`, `float_rect` and `close`), decision
T-010, and `crates/titanium/tests/dock.rs` for every behaviour below.

## Why

Lidar's dock is its own: the rules in `crates/li-shell/src/layout.rs` (1,255 lines, D-062) and the drawing in
`crates/lidar/src/shell/dock.rs` (551 lines). It has no tab dragging; a context menu stands in. `titanium::dock` is
gpui-base's `DockArea` (a tested layout tree with stable ids, drag-to-dock, resizing, zoom, serde) in Titanium's look,
plus floating tool windows and homes. Moving onto it gives Lidar real tab dragging and leaves one dock to maintain
across the three apps.

## How Lidar's model maps

| `li_shell::layout` | `titanium::dock` |
|---|---|
| `Node` tree, `Layout::root` | base's `PaneTree`, built with `DockLayout` (`h_split`, `v_split`, `tabs().panel_view(pane(entity), cx)`) and installed with `dock.area().set_center` |
| A pane id (`"Entities"`) | a pane entity implementing base's `Panel` (`panel_name` = the id, `closable`, `dump`) and `Pane` (`tab`: its `Tab`) |
| `Target::Tab(anchor)` | `Dock::dock_with(pane, anchor)` |
| `Target::Edge(anchor, side)` | `Dock::dock_beside(pane, anchor, Placement)` |
| `Target::Window(side)` | `Dock::dock_to_edge(pane, Placement)` (a fifth of the centre) |
| `float(id, rect)` | `Dock::float_rect(pane, origin, size)`; a tab let go outside the dock also floats |
| `dock_back(id)` | `Dock::dock(pane)`, or Dock on the floating tab's menu |
| `close` / `show` / `toggle` | `Dock::close(pane)` / `Dock::show(pane)`; toggle is `is_shown` then one of them |
| `activate(id)` | `Dock::show(pane)` (selects it when it's shown) |
| `Home { anchor, side }` | `Home::docked`: the group while the app runs, else `beside` (a lone group: the pane next to it and the side), else `neighbours` (a tab: the panes it shared the group with) |
| `set_sizes(path, sizes)` | `DockArea::set_split_sizes(node, sizes)` |
| `locked` (Lock Window Positions) | `Dock::set_locked` (the main area and its floating windows) |
| `LidarLayout.json` (`Layout::to_json`) | `Dock::dump` → `DockSnapshot` (serde): area, floating windows, homes; `Dock::load` rebuilds panes through base's `PanelRegistry` |

## Viewports

Camera, XY and the extra views draw through holes (`titanium::holes`). Make the dock with
`Dock::with_options(DockOptions { holes: true, .. })` in the main (hole) window and answer `Pane::holed` with true for
those panes: the dock then paints no background behind them, and their floating windows are hole windows. Use
`float_opened` to make a floating window owned by the main window (`winx::app_window::set_owner` with
`viewport::window_hwnd`), and `float_wrap` to put the main window's key scope around it so shortcuts work there.

## Steps

1. Make each pane a `Pane` (`crates/lidar/src/shell/panes.rs` and the `Env` panes): `Panel` + `Pane`, and register a
   builder per `panel_name` in `PanelRegistry` so a saved layout loads.
2. Replace `shell/dock.rs`'s drawing with the `Dock` entity's area; the pane menu calls the `Dock` methods above.
3. Keep `li_shell::layout` for one thing: reading an old `LidarLayout.json` (version 1) once and building the
   `DockLayout` and homes from it; then save `DockSnapshot` (bump the file's version, through the write guard).
   `RadiantDefaultWinPos.txt` import maps the same way.
4. Extra views (`open_extra_view`, slots) are panes the app creates on demand; `drop_extra_views` closes them.
5. Re-check the verified rows: SHELL-016, SHELL-A-463, -464, -465, SHELL-M-008, SHELL-D-070, -071, -072, FX-040,
   -041. The seven partial and four todo dock rows build on tab dragging and floating, which now exist.

## Differences to record (deviations or human checks)

- **Dragging.** Tabs drag onto a tab (before it), into a group's middle (joins it) or onto a group's side (splits it).
  There is no drag target along the window's edge; that move is the menu's `dock_to_edge`.
- **Dividers** are Titanium's resize handle (a hairline with a pill on hover), not an 8 px seam.
- **A floating window** is a tool window with Titanium's title bar. Closing it closes its panes; shown again, they
  float there again. Its last tab can be closed (the window goes).
- **Homes** follow the pane's group while the app runs; after a restart they use `beside` and `neighbours`, which
  is what Lidar's `anchor` and `side` say.

## Kit issues found

None blocking. The kit lacked "dock to the window edge", "beside a pane" and a closed-by-id pane; those were added for
this hand-over (`dock_to_edge`, `dock_beside`, `dock_with`, `close`, `float_rect`, `Home::docked.beside`).
