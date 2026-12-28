# Chase: the agent harness

A chase plane flies beside a test aircraft and reports what it sees, but it doesn't fly the aircraft. Chase works the
same way for Blackbird and Apex. It lets an agent (or you) see and drive the running app, render any screen in any
state, and measure frames, while adding nothing to the release build and as little code to the repo as possible.

## Why not another Shots

`Blackbird.Shots` and `Apex.Shots` grew into a second product: about 30k LOC of scenario code, slow full runs, and
screenshots nobody reads. Chase avoids that by design:

| Shots | Chase |
|---|---|
| Hand-written scenario per feature, mirroring the UI in code | No scenarios. Behaviour is tested in the core (T1) and in short view tests (T2). Chase is an interactive tool plus three generic jobs: shots, perf and smoke. |
| Finds controls by walking the visual tree with app-specific helpers | Generic semantic selectors (`#id`, `role:button "Build"`, `text:"…"`) over a registry every Titanium component fills in |
| Full suite run to see one state | `chase launch story:<name>` renders exactly one screen in one state in about a second |
| Every check takes a screenshot | Screenshots are on demand. The baseline set is limited to stories (see T3). |
| Grows with every feature | Size budget enforced by lint: probe ≤ 1,200 LOC, CLI ≤ 800 LOC. App-specific code is limited to fixtures and story registrations. |

## Pieces

```
crates/chase/
  src/probe/      in-app server, compiled only with feature "chase" (debug builds)
  src/cli/        the `chase` binary; also `chase mcp` (stdio MCP over the same verbs)
  src/select.rs   selector parsing and matching
  src/perf.rs     frame timeline, spans, budget checks against budgets.toml
crates/titanium/  each component calls `chase::register(…)` when the feature is on (zero cost otherwise)
crates/titanium-story/  the component gallery
blackbird --story <name>  app screens rendered with fixture services (debug builds)
xtask fixture     generates fake BO3 installs from fixtures/*.toml seeds
```

### The semantic registry

The registry is GPUI Kit's observation layer (`gpui_base::test_support`), confirmed in Phase 0. Any identified
element that calls `.test_support()` is recorded on every paint with its role, accessible label, value, states and
bounds. Without the `test-support` feature the call compiles to nothing. Every Titanium component calls it, and so do
many GPUI Kit components (DataTable, Select, menus, dialogs). Each node looks like this:

```
{ id, kind: "Button", role, label, value, state: [focused, disabled("No project selected"), busy], bounds, parent }
```

This is the agent's DOM. It comes from Titanium, not from GPUI internals, so it survives GPUI upgrades and carries
richer meaning than AccessKit: the component kind, its variant, and the reason it's disabled. AccessKit/UIA is
checked separately in T2 tests so screen readers and outside automation stay correct.

### Verbs

All verbs work against the most recent session unless you pass `--session`. Output is compact text sized for agent
context.

| Verb | Does | Example output |
|---|---|---|
| `chase launch <target>` | Starts `app` or `story:<name>` with `--fixture`, `--theme`, `--scale` and `--size` options; waits for the first frame | `session 4120 · story:build-log/errors · graphite · 1150×640 · first frame 212 ms` |
| `chase tree [--root sel] [--depth n]` | Prints the semantic tree, capped at 120 lines with a "narrow with --root" hint | `Button#build "Build" [primary] (1532,62 168×36)` |
| `chase shot [sel] [--out name]` | PNG of the window or one element; prints its path | `target/chase/shots/build-split.png (168×36)` |
| `chase capture [--out file]` | PNG of the window *as the screen shows it*, so 3D viewports (DirectComposition layers under GPUI) are in it. `shot` renders GPUI's scene alone and sees a viewport as a hole. Uses `PrintWindow` with full-content rendering, so a covered window still captures. About 25 ms. In scenarios: `capture <name>` (waits a frame first). | `captured 1402×901 to target/chase/shots/capture.png in 23 ms` |
| `chase act <action> <sel> [args]` | `click`, `dblclick`, `right`, `hover`, `key ctrl+b`, `type "zm_"`, `scroll down 5`, `drag <sel> <sel>`. Input goes through GPUI's in-process event dispatch, never OS-level SendKeys. | `clicked Button#build → BuildSession: running` |
| | Built so far as top-level verbs: `click`, `right`, `hover <sel>`, `drag <sel\|x,y> <dx> <dy>` (press, then a frame per step, release), `key`, `type`, `scroll`, `pointer` (what's under the mouse), `query <sel>` (matching nodes as JSON), `run <scenario>…`, `quit`. | `pointer (232,86) over TextInput … "Filter projects"` |
| `chase cmd <Command>` | Runs a command from the catalogue directly | `ran Build (Ctrl+B)` |
| `chase state [entity]` | JSON snapshot of app entities that implement `Inspect` | `{"build":{"status":"running","steps":["compile","link"]}}` |
| `chase wait <cond> [--timeout]` | `idle`, `el:<sel>`, `gone:<sel>`, `text:"…"`, `state:<path>=<v>` | `waited 1.84 s for text:"Build completed"` |
| `chase perf start` / `stop` / `report` | Records the frame timeline and spans. `report` compares against `budgets.toml`. | `p50 4.1 ms · p95 9.8 ms · worst 31 ms (LogView::render, 1.2 k lines) · 0 budget breaches` |
| `chase log [--since]` | Tail of `tracing` output | |
| `chase set theme\|scale\|size …` | Switches live, without relaunching | |
| `chase smoke` | Real-install run: launch, scan, build a small map, run it, close the game | Pass/fail per step |
| `chase mcp` | Exposes the same verbs as MCP tools for clients that prefer MCP | |

Ambiguous selectors return the candidates instead of failing, so the agent can narrow its query without a second
round trip.

## As built: scenarios and the runner

A check made once is kept as a **scenario** in the app's `scenarios/*.chase`, one step per line:

```
# Opening a menu, then pointing at its neighbour, opens the neighbour.
click role:button "File"
expect "New map or mod…"
hover role:button "Edit"
expect "Copy log"
expect no "New map or mod…"
mark role:log
drag 0 60 #split-reach-above
expect role:log | moved 0 60
expect #log/scrollbar | not value = fits
```

- **Actions:** `click`, `right`, `hover`, `key`, `type`, `scroll <px> [sel]`, `drag <dx> <dy> <sel|x,y>`,
  `set <key> <value>` (`set size 880x520` resizes the window), `wait [ms]`, `mark <sel>`, `timeout <ms>`.
- **Richer input.** Everything goes through `Window::dispatch_event`, with a frame drawn between the steps of a gesture:
  - `double-click <sel|x,y>` (`dblclick`; `triple-click` too) sends down and up with click count 1, then 2.
  - `middle`, `mouse-back` and `mouse-forward` click with that button.
  - **Modifiers** go in front of a verb, joined with `+`: `ctrl+click`, `shift+click`, `ctrl+shift+right`,
    `ctrl+double-click`, `shift+drag 0 60 #seam`. The window is told the modifiers are down (a `ModifiersChanged`
    event, and every mouse event carries them), and they are released after the gesture.
  - **A key in the middle of a drag:** `drag -40 10 #grip then key Esc` presses the key after the last move and before the
    release. For a gesture in your own steps use `mouse-down <sel|x,y>`, `mouse-move <dx> <dy>` (a frame per step), keys,
    `mouse-up` (the left button; `mouse-down` refuses to press twice).
  - **Holding a key:** `hold Space 500ms` (`1.5s`, or bare milliseconds) presses the key, draws frames for that long, then
    releases it. After 500 ms it repeats, as the OS repeats a held key (`KeyDownEvent::is_held`), so a button that
    answers Space clicks again. `key-down <key>` and `key-up <key>` do the two halves. Key names are lenient here:
    `Space`, `Esc`, `Shift-Tab`, `ctrl+b`.
  - The same verbs work from the CLI: `chase double-click '#grip'`, `chase hold space 500ms`, `chase ctrl+click '#row'`.
    `x,y` targets need no `inspect`; selectors do.
- **Checks:** `expect <sel>`, `expect no <sel>`, and `expect <sel> | <clause>`. A clause is a state (`focused`,
  `selected`, `checked`, `expanded`, `disabled`), `value ~ text` (contains), `value ^= text` (starts with), `label ~ text` / `label ^= text` (the same on the accessible name),
  `value = text`, or `moved <dx> <dy>` since its `mark`. `not` before a clause inverts it.
- **Tooltips and widget state:**
  - `expect tooltip "text"` (exactly), `expect tooltip ~ text` (contains), `expect tooltip` (any) and `expect no tooltip` after a
    `hover`. The check retries, so the tooltip's show delay costs nothing. A node under the pointer also carries the
    text: `expect #lock | tooltip ~ Lock`, and `chase query` prints it as `"tooltip"`. `chase tooltip` prints it.
  - `expect <sel> | disabled`, `checked` (a menu item's tick, a toggle) and `not disabled` read the node's states. GPUI has
    no disabled flag for a plain element and GPUI Kit's menu items carry no check, so Titanium reports them through
    `chase::hints` (see below).
  - A slider's node carries its value: `expect role:slider "Field of view" | value = 90`. Numeric clauses compare it:
    `value >= 40`, `value < 100`, `value > 0.5`, `value <= 3`.
- **Checks retry** until they hold or the timeout (20 s by default) runs out, and an action waits that long for its
  target to be drawn, so scenarios never sleep.
- **`expect named <sel>`** passes when every visible match has an accessible name: `expect named role:button`.
- **Script scenarios** (`scenarios/*.sh`) cover what a scenario can't: restarting the app, or the real window
  (`chase window [--move x,y]` reads and moves it through Win32). `chase check` runs them with `$C`, `$DATA` and `$APP_EXE`
  set, and they launch and quit the app themselves; `window.sh` is the example.
- **Selectors:** `#id` matches the last path segment, and `#log/scrollbar` matches the last two.

`chase check [scenario…]` builds the app with the probe and runs each scenario in a fresh app on a fresh copy of the
app's fixture data. The app's `chase.toml` says how: the build command, the exe, the fixture command, the env
(`crates/chase/src/runner.rs` has the format). `{data}` in an `[env]` value is the run's data folder, so several
variables can point inside the fixture. `chase launch app` makes the fixture when the data folder isn't there yet
(`--fresh` remakes it) and keeps it otherwise, so an app with `[data]` never starts against anything else. A failure names the line, what was
wanted and what was there:

```
FAIL scenarios/menus.chase:9: expect "Copy log"
    nothing visible matches "Copy log"
```

`chase check --built` skips the build, for a caller that has just done it (`cargo xtask check`).

A scenario also fails when its app hangs, crashes or fails as it quits. `chase quit` returns once the app has gone, and
fails the same way.

**Chase only ends what it started.** `check`, `golden` and `perf` keep the app and everything it starts in a job object,
which ends with the scenario. An app left running by `chase launch` or `hot` announces the token it was launched with, so
a later command knows it as Chase's. One you started by hand has no token: it is left running, and if it is in the way
the error names its process id.

### Hints: what GPUI can't say (`chase::hints`)

The semantic tree is GPUI's accessibility data, which has gaps. A component that knows better says so through
`chase::hints`, and the probe folds it into the node:

| Hint | Call | Shows as |
|---|---|---|
| A disabled or checked element | `hints::set_by_id(id, Hint { checked, disabled })` (the element id, matched against the node's last path segment) | `disabled` / `checked` in `states` |
| A menu item's state | `hints::set_by_label(label, Hint { .. })` (the item's accessible name) | the same, on `MenuItem` nodes only |
| The tooltip that is up | `hints::tooltip_shown(token, text)` from the tooltip view's `render`, `tooltip_gone(token)` from its `Drop` | `Node::tooltip` on the element under the pointer; the `tooltip` request |

Titanium does this for its buttons (disabled), menus built from `MenuEntry` (checked and disabled), sliders (disabled and
their value) and every tooltip made through `crate::tooltip::view`, when its `test-support` feature is on. It costs
nothing otherwise. An app's own elements call `chase::hints` directly. A tooltip built straight from Kit's `Tooltip::new`
is not seen; use `titanium`'s. The probe checks a tooltip is still drawn before reporting it (two frames), because Kit may keep a
hidden tooltip's view alive. An app's debug build enables it with `titanium/test-support` next to `chase/inspect` (the
story host's `inspect` feature does).

Titanium exposes what scenarios need, as real accessibility:
- every scrolling list's track is a `ScrollBar` whose value is `fits` or `120 of 840 px`;
- the split's seam is a `Splitter` valued at the top pane's height;
- the status bar is a `Status` valued at its message;
- dialogs are named by their title.

### Hot patching: `tools/hot.sh`

`sh tools/hot.sh <story>` runs the gallery under `dx serve --hot-patch` (GPUI 0.3.10's Subsecond): one full build,
then each saved source file is recompiled and patched into the running process, which redraws with its state kept.
Measured: a story's label changed in `titanium` was on screen 5.3 s after saving; in Apex (its `hot-reload` feature,
Apex's `docs/rust/hot-patching.md`) a label in its own crate, 4.6 s.

- **Install dx with `sh tools/install-dx.sh`** (dioxus-cli 0.7.10 with `tools/dx-stub-fix.patch`). Stock 0.7.10
  crashes on almost every patch on Windows: each call from a patch into the exe goes through a stub that does
  `movabs rax, addr; jmp rax`, and RAX carries `__chkstk`'s frame size, so any patched function with a frame over
  4 KB (most debug render code) probes gigabytes down the stack and overflows. Found by capturing the overflowing
  stack (a vectored exception handler and dbghelp): the patched `Stack::render` called `__chkstk` through such a stub
  with RAX holding `__chkstk`'s own address. The patch jumps with `jmp [rip+0]` instead. To report upstream.
- **Thread-locals stay out of the crate you're editing.** dx recompiles that whole crate into each patch, and on
  Windows a patch's own code reaches thread-locals through the wrong TLS slot: an access violation on the next frame
  (Apex's crash bookkeeping crashed it until its thread-locals moved to `ap_files::crash::thread_state`). Calls into
  crates that aren't rebuilt run in the exe, where the slot is right.
- **The gallery draws stories through `HotFn`.** It keeps the stories' fn pointers from startup; calling them through
  Subsecond's jump table is what makes a patched story the one drawn. GPUI's own `render_view` boundary covers views.
- **What still needs a rebuild** (`r` in dx): a change to a struct's fields or to `main`.
- **Building an app under dx.** dx embeds window resources of its own, so an app that embeds an icon in its build
  script fails to link ("duplicate resource") unless the script skips it under the feature; and a dx build stopped
  midway leaves a `libdeps-*.a` that fails the next ("unknown file type"): delete it.
- **Why a mirror.** `K:\Github\.cargo\config.toml` points `paths` at the main checkout, which clashes with a
  worktree's own crates; dx has no `--manifest-path` and resolves junctions. hot.sh copies the checkout outside
  `K:\Github` and copies each file saved here into the copy every second.
- **The gallery's `hot-reload` feature** turns on GPUI's and also builds `viewport`: a patch rebuilds every workspace
  crate that depends on the changed one, and dx only has the build arguments of crates it built.

### The fast loop: `chase hot`

`chase hot scenarios/to/file-menu.chase` rebuilds, restarts the app on fresh fake data, replays the scenario
to the screen being worked on and screenshots it to `target/chase/hot/now.png`. The app stays open afterwards for
`chase` to poke at. After a one-line edit that takes about 4 s: 3 s to build, 0.5 to start, 0.4 to replay.
`--watch` repeats it on every save under `crates/*/src`, and `--theme` picks a theme.

- **Theme colours reload live.** `chase hot` starts the app with `TITANIUM_THEMES` pointing at the
  `tokens/themes.json` of the titanium it builds against (a local checkout when patched). Saving that file repaints the open window in under a second, with no rebuild.
  A file that doesn't parse keeps the last good colours and says why.
- **Rust code isn't hot-patched.** It's a hot restart; the scenario puts you back where you were.
- **`scenarios/to/`** holds the short "get me to this screen" scenarios.
- **Finding GPUI Kit APIs.** `chase kit-index` writes a grep-able index of the locked versions' public API to
  `target/kit-index/`: `rg -i escape target/kit-index/`. `docs/kit-notes.md` has the behaviour the index
  can't show.

### Screens: `chase golden`

`scenarios/golden/screens.chase` walks through the main screens and every dialog with a `shot <name>` after each,
20 frames. `chase golden` runs it in Graphite, Slate, Midnight and Light (about a minute) and runs
`chase diff` against the accepted frames:

```
CHANGED graphite-main-map.png: 1530 px in (12,1073 214×14) → target/chase/golden-diff\graphite-main-map.png
SAME    graphite-run-target-menu.png is identical to graphite-batch.png: the steps between changed nothing
80 frames: 0 match, 80 to look at
```

- **What counts as a change.** A pixel differs when a channel moves by more than 24, and a frame changed when more
  than 80 pixels differ (a caret blink is about 30).
- **Diff images.** Each changed frame gets one image in `target/chase/golden-diff/`: baseline, actual, and the
  changed pixels in red. Only those need a look.
- **No-op steps fail.** Two consecutive identical frames mean the steps between did nothing, as when the old sweep's
  "update chip" frame silently matched the one before it.
- **Accepting.** `chase golden --accept` makes a run the accepted frames, and `--compare` re-checks the last run.
- **Baselines are local.** They live in the app's `.golden/` (git-ignored), because fonts, scaling and ClearType make
  frames machine-specific.
- **Proven.** Two independent runs matched on all 80 frames. A deliberate 2 px padding change was caught in every
  frame, at the status bar.
- **Deterministic runs.** `BLACKBIRD_STABLE_PIPE=<tag>` gives the Dragon progress pipe (shown in the log) the same
  name every run. The pointer rests on the status bar before shots, so no hover or tooltip timing leaks in. States
  that move on their own (a build in progress) are checked by scenarios, not frames.

### Reviewing the gallery: `chase sweep` and `chase review`

`chase sweep --out <dir> [--themes graphite,light] [--only button/]` runs `titanium-story --sweep` beside chase: one
process selects every story in every theme, waits two frames, and saves `<theme>/<story>.png` with the semantic tree
beside it as `.json` (`{"scale", "nodes"}`), plus `sweep.json` listing the shots. 216 shots take about 2 s; launching
the gallery once per shot took 71 s for 108. The frames are the same: a sweep and `chase launch` + `chase shot` matched
pixel for pixel on all 108 shots of Graphite and Light. `TITANIUM_THEMES` is read before the first frame, so a sweep
can try a token change without a rebuild.

`chase review <sweep> [<old-sweep>] [--port 8791]` serves a page on 127.0.0.1 for a person to look at the result:

- **Compare.** With an old sweep, each shot shows old | new | changed pixels (`chase diff`'s threshold), changed and
  new shots first. Holding O over a new shot shows the old one in its place.
- **Point.** Hovering a new shot outlines the element under the pointer with its role, label and id, from the tree
  saved beside the shot. Clicking takes a note on it.
- **Notes.** They save to `<sweep>/notes.json`: story, theme, chase selector (`#story/busy`, or role and label when
  there's no id), bounds, the clicked point and the text. Whoever fixes them reads that file, re-sweeps into a new
  folder and reviews it against the last; notes stay with the sweep they were written on. "Copy as Markdown" puts
  the open ones on the clipboard for a chat.

The sweep shows stories at rest. States reached by input (an open menu, a hovered tooltip) still need a scenario and
`chase shot`.

Rules learned building it:
- **Probes find each other beside the exe.** The probe and the CLI meet in `chase-sessions` next to their exe
  (`target/debug`, `target/release`). Share intermediate artifacts between workspaces with cargo's `build.build-dir`,
  not one `target-dir`: with a shared `target-dir` every app's build rewrites the same `chase.exe`, including the one
  that is running.
- **Ask cargo where the target folder is.** Chase reads `CARGO_TARGET_DIR`, else `target_directory` from
  `cargo metadata`, else `<root>/target`. Each app's fixture and data live in `chase-fixture/<exe>` and
  `chase-data/<exe>` there, so two apps can share one folder.
- **Synthetic input must look like real input.** A drag draws a frame between steps. GPUI Kit's resize handles read
  their drag state when they paint, so a drag squeezed into one frame was dropped every other time.
- **Prove a scenario can fail.** Break the behaviour on purpose and watch the scenario fail at the right line
  before trusting a pass.

## Perf gates

`chase perf run [file.chase…] [--out report.txt]` runs the `gate` blocks of an app's `perf/*.chase`, each file in a fresh
app on fresh data, and fails when a gate is over budget. Run it from a release build (`chase` refuses a debug build
unless `--allow-debug`); the app's repo does the build (Apex: `cargo xtask perf`). `chase.toml` says where things are:

```toml
[perf]
budgets = "budgets.toml"   # shared by apps: one table each ([apex], [blackbird])
section = "apex"
dir = "perf"
```

A gate names a budgets entry and measures one interaction, repeated:

```text
gate arrow_step warmup 5 runs 30 "Explorer: arrow one row"
  before key home            # untimed, every iteration (any scenario step)
  time key down up           # the measured input; down, up, down, up, ...
  after key escape           # untimed
end
```

`time` is `key`, `type`, `click`, `right`, `hover`, `scroll` or `set`. `key a b c` presses the next key each iteration and
`type abc` types the next character; `time click #open until #rows` also waits until `#rows` is visible (needs
`inspect`); `settle 400` keeps waiting at least that long (a debounce timer's work lands in it); `before every 7 <step>`
runs only on every seventh iteration. Per iteration the probe waits for the UI thread to go idle, applies the input,
and watches the thread until it has been idle for 60 ms. The sample is **the UI thread's own CPU time**
(`QueryThreadCycleTime` through `winx::thread_clock`, calibrated by spinning) for the input and everything it set off:
the app draws its own frames (nothing is forced, so only what the input made dirty is drawn), results other threads hand
back and timers firing later are in the window, and idle time costs nothing. The OS giving the core to another process
doesn't count either. Wall time, from the input to the last of the work, is printed beside it. Presenting is inside the
frames, so numbers run a little above Avalonia's, which stopped before the compositor. After the warm-up the median
must be within the budget and the nearest-rank p95 within
`p95_slack` times it (the rule Apex's C# Shots used). An entry with `target` reports it without gating on it.

## Test tiers

| Tier | What | Where | When | Typical time |
|---|---|---|---|---|
| T0 static | fmt, clippy (tiered), cargo-deny, `xtask lint` | whole workspace | every change | under 20 s warm |
| T1 core | Unit, property and golden tests for `bb-core`, `bo3`, `bb-services` and `winx` | the crates themselves | every change | seconds |
| T2 view | `#[gpui_kit::test]` headless: click, press and input on a screen, then assert entity state, focus, the dispatched command and the AccessKit role/name | `crates/blackbird/tests/<screen>.rs` | every change touching UI | seconds |
| T3 shots | Each story rendered offscreen in Graphite, Slate, Midnight and Light (plus 1.5× for screens) and compared to baselines with a perceptual tolerance | `xtask shots` | UI changes, and CI | under 1 min |
| T4 perf | `chase perf run` over `gate` blocks in `perf/*.chase` on fixtures, checked against `budgets.toml` (see Perf gates) | `xtask perf` | hot-path changes, nightly, before release | 1–3 min |
| T5 smoke | `chase smoke` on the real install | your machine | before each release | about 2 min |

Rules that keep the tiers light:
- **Behaviour goes in T1.** If a T2 test needs more than about 15 lines of setup, the logic is in the wrong layer: move
  it into `bb-core` and test it there.
- **T2 asserts state, not pixels.** T3 asserts pixels, and only for stories.
- **Baselines belong to stories.** Delete a story and its baselines go too. `xtask shots --prune` removes orphans.
  The target is about 300 images across both apps. If the count grows past that, merge stories, don't add tiers.
- **No sleeps.** Every wait is a `chase wait` condition or a T2 `run_until_parked()`.
- **Transcripts are CLI lines, not a scripting language.** They read exactly like what an agent typed.

## Stories and fixtures

- **Component stories** live beside each component (`pub fn stories() -> Stories`) and cover kinds × sizes × states.
  `titanium-story` collects them.
- **Screen stories** live in `crates/blackbird/src/stories.rs`. Each is a name plus a function that builds the screen
  over fixture services in a given state:

```rust
stories![
    "main/empty-no-install"   => |cx| MainWindow::story(cx, Fixture::NoInstall),
    "main/idle"               => |cx| MainWindow::story(cx, Fixture::Small),
    "build-log/streaming"     => |cx| MainWindow::story(cx, Fixture::Small.building(Script::ZmCastle, 0.41)),
    "build-log/errors"        => |cx| MainWindow::story(cx, Fixture::Small.built(Outcome::Errors)),
    "palette/open"            => |cx| MainWindow::story(cx, Fixture::Small.palette("")),
    "dialog/new-map/invalid"  => |cx| NewProjectDialog::story(cx, "Zm castle", Fixture::Small),
    "publish/preflight-block" => |cx| PublishDialog::story(cx, Fixture::Published.blocked()),
];
```

- **Fixtures** come from `fixtures/*.toml` seeds, which declare games, tools, maps, mods, a Steam library layout and
  broken variants. `xtask fixture` materialises them into temp folders. Services get fake implementations behind the
  same traits:
  - `FakeSteam`: canned item IDs, upload stages, failures on demand.
  - `ScriptedRunner`: replays recorded cod2map, linker and bb-linker output with its real timing, from `golden/runs/`.
  - `FakeClock`.

  T1, T2, T3, stories and Chase all use the same fixtures and fakes.
- Every screen state named in parity.md has a story. That is the full extent of story coverage.

## The agent's loop

```
cargo xtask check                                   # T0 + T1 for touched crates, seconds
chase launch story:build-log/errors --theme slate   # see the exact state being worked on
chase tree --root '#log-header'                     # read structure before pixels
chase shot '#log-header'                            # look only where it matters
  …edit…
cargo build -p blackbird && chase relaunch          # incremental rebuild keeps the same story, theme and size
chase act click 'role:button "2 errors"' && chase tree --root '#log'
cargo xtask verify                                  # T0–T3 for affected crates and stories before calling it done
chase perf report                                   # only if the change touched a hot path
```

Theme JSON hot-reloads, so palette and spacing work doesn't need a rebuild. Build times for Rust edits stay short
because:
- screens are split into small modules;
- dependencies are built at `opt-level = 2` in dev while workspace crates stay at `opt-level = 1`;
- `blackbird` holds only views; logic edits in `bb-core` don't relink GPUI-heavy code until the app is rebuilt.

## Phase 0 verification results

| Assumption | Result |
|---|---|
| `Window::render_to_image` works on Windows | **Confirmed.** It renders the live window through the DirectX renderer when the probe's `test-support` feature is on, with no visible side effects. Element shots are crops using the scale factor. |
| In-process input reaches components like real input | **Confirmed.** `chase click` dispatches mouse move, down and up through `Window::dispatch_event`. A Titanium button's handler ran and its label updated (0 → 1 → 2). Keystrokes go through `Window::dispatch_keystroke`. |
| A semantic tree without custom instrumentation | **Better than planned.** GPUI Kit's `test_support` registry supplies role, label, states and bounds, so Titanium only calls `.test_support()`. |
| Registry overhead ≤ 5% frame time | **Not measured yet.** Measure it with the 125k-row DataTable spike. |
| Offscreen capture for T3 (`VisualTestAppContext`) | **Not needed so far.** T3 can render stories through the probe in a real window. Revisit if CI needs headless runs. |

First launch to first frame of a story in a debug build: about 530–680 ms.
