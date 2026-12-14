# titanium-kit

The parts Blackbird and Apex share, kept out of both apps' repos:

| Crate | What it is |
|---|---|
| `titanium` | The design system on GPUI Kit: tokens, four themes, and the components the apps compose. |
| `titanium-story` | The component gallery (`chase launch story:<name>`). |
| `chase` | The harness: the in-app probe, the `chase` CLI, scenarios, screenshot diffs, and the runner (`check`, `golden`, `hot`). |
| `winx` | Small safe wrappers over the Win32 calls both apps need. |
| `updates` | App self-update: GitHub release check, verified download, install now or on close, relaunch, What's new. The app passes an `UpdateConfig`; see `docs/updates.md`. |
| `viewport` | Native D3D11 viewports under GPUI: a render thread, DirectComposition layers below the UI, seen through Titanium's holes (`titanium::holes`). |
| `titanium-lint` | The lints both apps share: `gen-clippy` writes each tier's clippy.toml (every GPUI `Styled` method banned in the app tier), and `lint` runs the syn rules (copy, render, escape hatches, component docs). Its own workspace, without GPUI; see `docs/titanium.md`, "Lints". |

## Using it from an app

```toml
# Cargo.toml (workspace)
[workspace.dependencies]
gpui-kit = { version = "=1.0.0", default-features = false, features = ["assets", "gpui-pre"] }  # the same as titanium-kit's
titanium = { git = "https://github.com/Blakintosh/titanium-kit", rev = "<commit>" }
chase = { git = "https://github.com/Blakintosh/titanium-kit", rev = "<commit>" }
winx = { git = "https://github.com/Blakintosh/titanium-kit", rev = "<commit>" }
updates = { git = "https://github.com/Blakintosh/titanium-kit", rev = "<commit>" }
```

The app keeps a `chase.toml` (how to build and start it, its fixture, its golden screens; see
`crates/chase/src/runner.rs`) and its own `scenarios/`. Then, from the app's workspace:

```
cargo build -p <app> -p chase --features <app>/chase
# target/ below is the cargo target folder; `cargo metadata` prints it (one folder can serve every workspace)
target/debug/chase check            # every scenario, each in a fresh app on fresh fixture data
target/debug/chase golden           # the screens in every theme against the accepted frames
target/debug/chase hot to.chase     # rebuild, restart, replay to a screen, screenshot (~4 s); --watch
target/debug/chase kit-index        # a grep-able index of GPUI Kit's public API
```

## Working on the kit and an app together

Point the app at this checkout without committing anything, in a `.cargo/config.toml` above both repos (for
example `J:\Github\.cargo\config.toml`):

```toml
[patch."https://github.com/Blakintosh/titanium-kit"]
titanium = { path = "J:/Github/titanium-kit/crates/titanium" }
chase = { path = "J:/Github/titanium-kit/crates/chase" }
winx = { path = "J:/Github/titanium-kit/crates/winx" }
updates = { path = "J:/Github/titanium-kit/crates/updates" }
```

Edits here then show up in the app's next build. When they're done, commit here and bump the app's `rev`.

## Landing a kit change

Every app builds this checkout's working tree through the `paths` override, so main is never left with uncommitted or
half-done work for long. Kit work goes through a worktree; the exception is an app's agent fixing a kit defect or adding
a missing component its app needs, directly in the main checkout, small, gated and committed promptly (AGENTS.md).

1. Work on a branch in a worktree (`git worktree add ../titanium-kit-<name> -b <name>`).
2. `sh tools/check.sh` in that worktree is the gate: the kit with its tests, `titanium-lint selftest` and `doc-check`,
   then Apex, Blackbird and Lidar compiled against that worktree (not main), and each app's escape-hatch counts. Each step's log goes to `target/check-logs/`.
3. Green: merge into main (the owner doesn't need to approve; an agent may merge its own green branch). Red: fix the
   kit, not the app. A gap an app works around (a `disallowed` allow, a private copy of a component) is a kit
   change.
4. `sh tools/bump-apps.sh` points all three apps at the new commit together; each app commits its `Cargo.toml` and
   `Cargo.lock`.

Docs: `DESIGN.md` (the rules every screen follows, the closed component and variant lists; start here), `AGENTS.md`, `docs/decisions.md`, `docs/updates.md` (the updater and its config), `docs/titanium.md` (components, tokens and lints), `docs/chase.md` (the harness), `docs/kit-notes.md` (GPUI and
GPUI Kit behaviour worth knowing before you fight it).
