# Hand-over for the Lidar loop: generate clippy.toml with `titanium-lint gen-clippy`

Status: proposal (2026-10-31). The kit side is done; Apex and Blackbird already run it. Lidar's code changes go through
its loop, so this is for the dispatcher to schedule. Nothing here has been applied in `lidar-private`.

## Why

`crates/lidar/clippy.toml` is a hand copy of Apex's (itself a copy of Blackbird's) and bans only `p_4`, `gap_2` and
`rounded_md` of the `Styled` family, so `.p_3()`, `.mt_2()`, `.bg()`, `.text_color()` and the rest are open. The generated
file bans every `Styled` and `StyledExt` method, read from the pinned gpui sources. `tools/check.sh` already prints
Lidar's escape-hatch count (55 lines naming `clippy::disallowed` in `*.rs`, 0 `allow(TI-)`); it will also check the
generated files once Lidar has a `titanium-lint.toml` (today it prints `skip  clippy-files-lidar`).

## What to do

1. Add `titanium-lint.toml` at the workspace root (beside `Cargo.toml`). Start from this and adjust the tiers after
   reading each crate; `lidar` is the only crate that draws UI (it is the one that depends on `titanium`):

   ```toml
   [vars]
   io = "li-env"          # the crate that does the app's IO (the guard); the tier sources name it in their reasons

   [[clippy.file]]
   path = "crates/lidar/clippy.toml"
   tier = "app"

   [[clippy.file]]
   path = "crates/li-shell/clippy.toml"
   tier = "core"
   # likewise li-doc, li-geom, li-autosave (core); lidar-cli, xtask (base); li-env (platform)

   [lint]
   proper-nouns = ["Lidar", "Black Ops III", "Radiant", "Mod Tools", "Workshop", "Steam"]
   exclude = ["vendor"]
   ```

   Lidar's existing escape files (`harness.rs`, `build.rs`, and the shell modules that allow `clippy::disallowed`) become
   `[[lint.escape]]` entries only if they wrap one API for the rest of the app; the others stay per-line allows with
   a reason (TI-ARCH-03).
2. Run `titanium-lint --root . gen-clippy` (build it from `K:\Github\titanium-kit\crates\titanium-lint`). Expect
   `crates/lidar/clippy.toml` to grow to about 3,300 lines.
3. `cargo clippy --workspace` through `tools/loop/locked.sh`. Apex came out clean (exit 0, no diagnostics) and Blackbird
   with one unrelated warning, so Lidar may too; anything it reports is a screen using a banned `Styled` method, which
   is the thing to fix (or, if Titanium lacks a component for it, a kit gap: D-120, report it as a Kit issue).
4. Commit the toml and the regenerated files. `sh K:\Github\titanium-kit\tools\check.sh` then verifies them
   (`clippy-files-lidar`).

## Counts to report

Lidar `clippy::disallowed` lines before and after (55 now), and the `allow(TI-)` count (0).
