//! The app-level commands: `chase check`, `golden`, `hot`, `clean` and `window`. Everything specific to the app comes
//! from `chase.toml`, found by walking up from the current folder; the app's repo holds that file and its scenarios,
//! and nothing else of Chase's.
//!
//! ```toml
//! [app]
//! exe = "modlauncher"                                          # target/<profile>/<exe>.exe
//! build = ["cargo", "build", "-q", "-p", "blackbird", "-p", "chase", "--features", "blackbird/chase"]
//!
//! [data]                                                       # optional: a fresh copy of a fixture every run
//! env = "BLACKBIRD_DATA_DIR"
//! fixture = ["cargo", "xtask", "fixture", "{dir}", "{data}"]   # {dir}: where to write it; {data}: where it will run
//!
//! [env]                                                        # set for the app (and script scenarios)
//! BLACKBIRD_MICA = "0"
//! APEX_BO3_ROOT = "{data}/install"                             # {data}: the fresh data folder of this run
//!
//! [stable]                                                     # optional: a per-checkout tag, for stable frames
//! env = "BLACKBIRD_STABLE_PIPE"
//!
//! [window]                                                     # optional: merged into a JSON file of the fixture
//! file = "settings.json"                                       # for golden and hot, so frames are one size
//! values = { WindowWidth = 1536.0, WindowHeight = 1095.0 }
//!
//! [golden]
//! scenario = "scenarios/golden/screens.chase"
//! themes = ["graphite", "slate", "midnight", "treyarch", "light"]
//! ```

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, anyhow, bail};
use serde::Deserialize;

use chase::protocol::{Request, sessions_dir};

#[derive(Deserialize)]
struct Config {
    app: App,
    data: Option<Data>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    stable: Option<Stable>,
    window: Option<Seed>,
    golden: Option<Golden>,
    perf: Option<PerfConfig>,
    #[serde(default = "default_scenarios")]
    scenarios: String,
}

#[derive(Deserialize)]
struct App {
    exe: String,
    build: Vec<String>,
}

#[derive(Deserialize)]
struct Data {
    env: String,
    fixture: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Stable {
    env: String,
}

#[derive(Deserialize)]
struct Seed {
    file: String,
    values: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Golden {
    scenario: String,
    themes: Vec<String>,
    #[serde(default = "default_golden_dir")]
    dir: String,
}

/// `[perf]`: where `chase perf run` finds its gates and budgets. The budgets file is shared by apps (one section each).
#[derive(Deserialize)]
struct PerfConfig {
    #[serde(default = "default_budgets")]
    budgets: String,
    /// The table of the budgets file that belongs to this app (`apex`, `blackbird`).
    section: String,
    #[serde(default = "default_perf_dir")]
    dir: String,
}

fn default_budgets() -> String {
    "budgets.toml".into()
}

fn default_perf_dir() -> String {
    "perf".into()
}

fn default_scenarios() -> String {
    "scenarios".into()
}

fn default_golden_dir() -> String {
    ".golden".into()
}

/// The app's `chase.toml` and the folder it's in.
pub struct Project {
    root: PathBuf,
    config: Config,
}

impl Project {
    pub fn find() -> anyhow::Result<Project> {
        let start = std::env::current_dir()?;
        for dir in start.ancestors() {
            let path = dir.join("chase.toml");
            if path.is_file() {
                let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
                let config: Config = toml::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
                return Ok(Project { root: dir.to_path_buf(), config });
            }
        }
        bail!("no chase.toml in {} or above; it says how to build and start the app", start.display())
    }

    /// The app's exe, beside this `chase` (both are built into the same target folder).
    pub fn app_exe(&self) -> anyhow::Result<PathBuf> {
        let dir = std::env::current_exe()?.parent().map(PathBuf::from).context("locating chase")?;
        Ok(dir.join(crate::exe(&self.config.app.exe)))
    }

    fn target(&self) -> PathBuf {
        chase::target_dir(&self.root)
    }

    fn data_dir(&self) -> PathBuf {
        // Per app: Apex and Blackbird can share one target folder.
        self.target().join("chase-data").join(&self.config.app.exe)
    }

    fn template_dir(&self) -> PathBuf {
        self.target().join("chase-fixture").join(&self.config.app.exe)
    }

    /// What the app gets: the config's `[env]` (`{data}` in a value is the data folder), the fresh data folder, and
    /// the stable tag.
    pub fn env(&self) -> Vec<(String, String)> {
        let data = self.data_dir().to_string_lossy().into_owned();
        let mut env: Vec<(String, String)> =
            self.config.env.iter().map(|(k, v)| (k.clone(), v.replace("{data}", &data))).collect();
        if let Some(data) = &self.config.data {
            env.push((data.env.clone(), self.data_dir().to_string_lossy().into_owned()));
        }
        if let Some(stable) = &self.config.stable {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            self.root.hash(&mut hasher);
            env.push((stable.env.clone(), format!("c{:08x}", hasher.finish() as u32)));
        }
        env
    }

    /// Stops this build's app if it's running, never another build or the installed one.
    fn stop_app(&self) -> anyhow::Result<()> {
        end_running(&self.app_exe()?);
        Ok(())
    }

    fn build(&self) -> anyhow::Result<()> {
        self.stop_app()?;
        let [program, args @ ..] = self.config.app.build.as_slice() else { bail!("[app] build is empty") };
        let output = Command::new(program).args(args).current_dir(&self.root).output().context("running the build")?;
        if !output.status.success() {
            bail!("the build failed:\n{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        }
        Ok(())
    }

    /// Writes the fixture's pristine copy (if the app has one), with `[window]` merged in when `seed` is set.
    fn make_template(&self, seed: bool) -> anyhow::Result<()> {
        let Some(data) = &self.config.data else { return Ok(()) };
        let template = self.template_dir();
        remove(&template)?;
        std::fs::create_dir_all(&template)?;
        if let Some(fixture) = &data.fixture {
            let (dir, run) = (template.to_string_lossy(), self.data_dir());
            let args: Vec<String> = fixture.iter().map(|a| a.replace("{dir}", &dir).replace("{data}", &run.to_string_lossy())).collect();
            let [program, rest @ ..] = args.as_slice() else { bail!("[data] fixture is empty") };
            let output = Command::new(program).args(rest).current_dir(&self.root).output().context("making the fixture")?;
            if !output.status.success() {
                bail!("the fixture command failed:\n{}", String::from_utf8_lossy(&output.stderr));
            }
        }
        if seed && let Some(window) = &self.config.window {
            let path = template.join(&window.file);
            let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".into());
            let mut json: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
            if let Some(object) = json.as_object_mut() {
                object.extend(window.values.clone());
            }
            std::fs::write(&path, serde_json::to_string_pretty(&json)?)?;
        }
        Ok(())
    }

    /// `chase launch app`: an app with `[data]` never starts without its fixture. The data folder is made from the
    /// fixture when it isn't there yet (or `fresh` asks), and kept otherwise, so a relaunch finds what the last run
    /// left (a session to restore). `{data}` in `[env]` without `[data]` is refused rather than passed on literally.
    pub fn ensure_data(&self, fresh: bool) -> anyhow::Result<()> {
        if self.config.data.is_none() {
            if self.config.env.values().any(|v| v.contains("{data}")) {
                bail!("[env] uses {{data}} but chase.toml has no [data] fixture to make it");
            }
            return Ok(());
        }
        let made = std::fs::read_dir(self.data_dir()).is_ok_and(|mut d| d.next().is_some());
        if fresh || !made {
            self.make_template(false)?;
            self.fresh_data()?;
        }
        Ok(())
    }

    fn fresh_data(&self) -> anyhow::Result<()> {
        if self.config.data.is_none() {
            return Ok(());
        }
        let data = self.data_dir();
        end_programs_in(&data);
        remove(&data)?;
        copy_dir(&self.template_dir(), &data)
    }

    fn launch(&self, theme: Option<&str>) -> anyhow::Result<()> {
        self.launch_with(theme, &[])
    }

    fn launch_with(&self, theme: Option<&str>, extra: &[(String, String)]) -> anyhow::Result<()> {
        let mut env = self.env();
        env.extend(extra.iter().cloned());
        crate::launch_app(&self.app_exe()?, &env)?;
        if let Some(theme) = theme {
            crate::send(Request::Set { key: "theme".into(), value: theme.into() })?;
        }
        Ok(())
    }

    /// Asks the app to quit through its probe and waits for it to go; ends it if it won't.
    fn quit(&self) -> anyhow::Result<()> {
        let pid = std::fs::read_to_string(sessions_dir().join("current")).ok().and_then(|p| p.trim().parse::<u32>().ok());
        if crate::send(Request::Quit).is_ok()
            && let Some(pid) = pid
        {
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until && alive(pid) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        self.stop_app()
    }
}

/// `chase check [scenario…]`: each scenario in a fresh app on fresh data. Script scenarios (`*.sh`) drive the app
/// themselves, with `C`, `DATA` and `APP_EXE` set.
pub fn check(project: &Project, only: &[String]) -> anyhow::Result<String> {
    project.build()?;
    project.make_template(false)?;
    let scenarios = if only.is_empty() { scenario_files(&project.root.join(&project.config.scenarios))? } else { only.iter().map(PathBuf::from).collect() };
    if scenarios.is_empty() {
        bail!("no scenarios in {}, so nothing was checked", project.root.join(&project.config.scenarios).display());
    }
    let mut failed = 0;
    for scenario in &scenarios {
        project.fresh_data()?;
        let shown = scenario.strip_prefix(&project.root).unwrap_or(scenario).display().to_string();
        let outcome = if scenario.extension().is_some_and(|e| e == "sh") { script(project, scenario) } else { scripted(project, scenario) };
        match outcome {
            Ok(text) => line(&format!("PASS {shown}{text}")),
            Err(error) => {
                failed += 1;
                line(&format!("FAIL {shown}\n    {}", format!("{error:#}").replace('\n', "\n    ")));
            }
        }
        project.quit().ok();
    }
    let summary = format!("{} scenarios, {failed} failed", scenarios.len());
    if failed > 0 { bail!("{summary}") } else { Ok(summary) }
}

fn scripted(project: &Project, scenario: &Path) -> anyhow::Result<String> {
    project.launch(None)?;
    let report = crate::scenario::run(&[scenario.to_string_lossy().into_owned()], None, &crate::send)?;
    Ok(report.lines().next().and_then(|l| l.rsplit_once(" (")).map(|(_, steps)| format!(" ({steps}")).unwrap_or_default())
}

fn script(project: &Project, scenario: &Path) -> anyhow::Result<String> {
    let chase = std::env::current_exe()?;
    let mut command = Command::new("bash");
    command.arg(scenario).current_dir(&project.root).envs(project.env());
    command.env("C", &chase).env("DATA", project.data_dir()).env("APP_EXE", project.app_exe()?);
    let output = command.output().context("running bash")?;
    let text = String::from_utf8_lossy(&output.stdout).trim_end().to_string();
    if output.status.success() {
        Ok(if text.is_empty() { String::new() } else { format!("\n{text}") })
    } else {
        Err(anyhow!("{text}{}", String::from_utf8_lossy(&output.stderr)))
    }
}

/// `chase perf run [gates.chase…] [--out file] [--allow-debug]`: each gates file in a fresh app on fresh data, checked
/// against the budgets file named in `[perf]`. Run it from a release build of `chase` and the app (the build is the
/// caller's: `cargo xtask perf` in Apex). Exits with a failure when a gate is over budget.
pub fn perf(project: &Project, only: &[String], out: Option<&str>, allow_debug: bool) -> anyhow::Result<String> {
    if cfg!(debug_assertions) && !allow_debug {
        bail!("chase perf run measures an optimised build: build with --release and run that chase (or pass --allow-debug to see the numbers anyway)");
    }
    let perf = project.config.perf.as_ref().context("chase.toml has no [perf]")?;
    let budgets_file = project.root.join(&perf.budgets);
    let budgets = crate::gate::Budgets::load(&budgets_file, &perf.section)?;
    let files = if only.is_empty() {
        scenario_files(&project.root.join(&perf.dir))?.into_iter().filter(|p| p.extension().is_some_and(|e| e == "chase")).collect()
    } else {
        only.iter().map(PathBuf::from).collect::<Vec<_>>()
    };
    let mut transcript = vec![format!(
        "chase perf run · {} · budgets {} [{}] · p95 may run {}x over · UI-thread CPU, {} gates files",
        if cfg!(debug_assertions) { "DEBUG build, not comparable with the budgets" } else { "release build" },
        perf.budgets,
        perf.section,
        budgets.slack,
        files.len()
    )];
    project.make_template(false)?;
    let mut failed = 0;
    for file in &files {
        project.fresh_data()?;
        let shown = file.strip_prefix(&project.root).unwrap_or(file).display().to_string();
        let outcome = project
            .launch(None)
            .and_then(|()| crate::scenario::run_with(&[file.to_string_lossy().into_owned()], None, Some(&budgets), &crate::send));
        project.quit().ok();
        match outcome {
            Ok(report) => transcript.push(report),
            Err(error) => {
                failed += 1;
                transcript.push(format!("{error:#}"));
            }
        }
        line(transcript.last().map_or("", String::as_str));
        let _ = &shown;
    }
    let summary = format!("{} gates files, {failed} failed", files.len());
    transcript.push(summary.clone());
    if let Some(out) = out {
        std::fs::write(out, transcript.join("\n") + "\n").with_context(|| format!("writing {out}"))?;
    }
    if failed > 0 { bail!("{summary}") } else { Ok(summary) }
}

/// `chase golden [--accept|--compare]`: the golden scenario in every theme, compared with the accepted frames.
pub fn golden(project: &Project, accept: bool, compare_only: bool) -> anyhow::Result<String> {
    let golden = project.config.golden.as_ref().context("chase.toml has no [golden]")?;
    let run = project.target().join("chase/golden-run");
    let accepted = project.root.join(&golden.dir);
    if !compare_only {
        project.build()?;
        project.make_template(true)?;
        remove(&run)?;
        for theme in &golden.themes {
            project.fresh_data()?;
            project.launch(Some(theme))?;
            let shots = run.join(theme);
            let outcome = crate::scenario::run(&[project.root.join(&golden.scenario).to_string_lossy().into_owned()], Some(&shots), &crate::send);
            project.quit()?;
            outcome.with_context(|| format!("the golden scenario in {theme}"))?;
            line(&format!("{theme}: done"));
        }
    }
    if accept {
        remove(&accepted)?;
        copy_dir(&run, &accepted)?;
        return Ok(format!("accepted the run into {}", accepted.display()));
    }
    let out = project.target().join("chase/golden-diff");
    remove(&out)?;
    crate::diff::run(&accepted, &run, Some(&out))
}

/// `chase hot [to.chase] [--theme t] [--watch]`: rebuild, restart on fresh data, replay to the screen, screenshot.
pub fn hot(project: &Project, to: Option<&str>, theme: Option<&str>, watch: bool) -> anyhow::Result<String> {
    if project.config.data.is_some() && !project.template_dir().join(".chase-hot").exists() {
        project.make_template(true)?;
        std::fs::write(project.template_dir().join(".chase-hot"), "")?;
    }
    // Theme colours reload live from whichever titanium the app builds against (the pinned one, or a local checkout).
    let tokens: Vec<(String, String)> =
        titanium_tokens(&project.root).map(|p| ("TITANIUM_THEMES".to_string(), p.to_string_lossy().into_owned())).into_iter().collect();
    let once = || -> anyhow::Result<String> {
        let t0 = Instant::now();
        project.quit().ok();
        project.build()?;
        let built = t0.elapsed();
        project.fresh_data()?;
        project.launch_with(theme, &tokens)?;
        let launched = t0.elapsed();
        let out = project.target().join("chase/hot");
        if let Some(to) = to {
            crate::scenario::run(&[to.to_string()], Some(&out), &crate::send)?;
        }
        let replayed = t0.elapsed();
        let shot = out.join("now.png");
        crate::send(Request::Shot { selector: None, out: shot.to_string_lossy().into_owned() })?;
        Ok(format!(
            "ready in {:.1} s (build {:.1}, launch {:.1}, replay {:.1}) → {}",
            t0.elapsed().as_secs_f32(),
            built.as_secs_f32(),
            (launched - built).as_secs_f32(),
            (replayed - launched).as_secs_f32(),
            shot.display()
        ))
    };
    if !watch {
        return once();
    }
    line(&once().unwrap_or_else(|e| format!("{e:#}")));
    let sources = project.root.join("crates");
    let mut seen = newest(&sources, to.map(Path::new));
    line("watching for saves (Ctrl+C to stop)");
    loop {
        std::thread::sleep(Duration::from_millis(400));
        let now = newest(&sources, to.map(Path::new));
        if now > seen {
            std::thread::sleep(Duration::from_millis(300));
            seen = newest(&sources, to.map(Path::new));
            line(&once().unwrap_or_else(|e| format!("{e:#}")));
        }
    }
}

/// `chase window [--move x,y]`: the app's window as the user sees it (logical pixels), moved first if asked.
pub fn window(move_to: Option<&str>) -> anyhow::Result<String> {
    let pid: u32 = std::fs::read_to_string(sessions_dir().join("current")).context("no chase session")?.trim().parse()?;
    #[cfg(windows)]
    {
        if let Some(to) = move_to {
            let (x, y) = to.split_once(',').context("--move x,y")?;
            if !winx::app_window::move_window(pid, x.trim().parse()?, y.trim().parse()?) {
                bail!("the app has no window to move");
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let r = winx::app_window::window_rect(pid).context("the app has no window")?;
        Ok(format!("{} {} {} {} {}", r.x, r.y, r.width, r.height, u8::from(r.maximized)))
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, move_to);
        bail!("chase window is Windows-only")
    }
}

/// `chase capture [--out file]`: the app's window as the screen shows it, 3D viewports included (`chase shot` renders
/// GPUI's scene alone, so a viewport is a hole there). Works while the window is covered.
pub fn capture(out: Option<&str>) -> anyhow::Result<String> {
    let out = out.map_or_else(|| chase::shots_dir().join("capture.png"), PathBuf::from);
    capture_to(&out)
}

pub fn capture_to(out: &Path) -> anyhow::Result<String> {
    let pid: u32 = std::fs::read_to_string(sessions_dir().join("current")).context("no chase session")?.trim().parse()?;
    #[cfg(windows)]
    {
        let started = Instant::now();
        let (w, h, rgba) = winx::app_window::capture(pid).context("the app has no window to capture")?;
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        image::RgbaImage::from_raw(w, h, rgba).context("capture size")?.save(out)?;
        Ok(format!("captured {w}×{h} to {} in {} ms", out.display(), started.elapsed().as_millis()))
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, out);
        bail!("chase capture is Windows-only")
    }
}

/// `chase clean [--apply]`: what build output is using the disk, and (with `--apply`) removing what's rebuildable:
/// incremental caches, and agent worktrees' target folders.
pub fn clean(project: &Project, apply: bool) -> anyhow::Result<String> {
    let target = project.target();
    let mut found = Vec::new();
    for profile in ["debug", "release"] {
        found.push(target.join(profile).join("incremental"));
    }
    if let Ok(top) = git_toplevel(&project.root) {
        for worktree in std::fs::read_dir(top.join(".claude/worktrees")).into_iter().flatten().flatten() {
            for candidate in [worktree.path().join("target"), worktree.path().join("rust/target")] {
                found.push(candidate);
            }
        }
    }
    let mut report = Vec::new();
    for path in found.into_iter().filter(|p| p.is_dir()) {
        let size = dir_size(&path);
        if apply {
            remove(&path)?;
            report.push(format!("removed {:>6.1} GB  {}", gb(size), path.display()));
        } else {
            report.push(format!("{:>6.1} GB  {}", gb(size), path.display()));
        }
    }
    report.push(format!("{:>6.1} GB  {} (all build output)", gb(dir_size(&target)), target.display()));
    if !apply {
        report.push("chase clean --apply removes the lines above the last; all of it rebuilds".into());
    }
    Ok(report.join("\n"))
}

/// `tokens/themes.json` of the titanium the app at `root` resolves to.
fn titanium_tokens(root: &Path) -> Option<PathBuf> {
    let output = Command::new("cargo").args(["metadata", "--format-version", "1", "--offline"]).current_dir(root).output().ok()?;
    let meta: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    meta["packages"].as_array()?.iter().find(|p| p["name"] == "titanium").and_then(|p| {
        let manifest = PathBuf::from(p["manifest_path"].as_str()?);
        Some(manifest.parent()?.join("tokens/themes.json")).filter(|t| t.is_file())
    })
}

fn scenario_files(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let listing = || format!("listing {}", dir.display());
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(listing)? {
        let path = entry.with_context(listing)?.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "chase" || e == "sh") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn newest(dir: &Path, also: Option<&Path>) -> SystemTime {
    let mut newest = also.and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "target") {
                    dirs.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs")
                && let Ok(modified) = entry.metadata().and_then(|m| m.modified())
            {
                newest = newest.max(modified);
            }
        }
    }
    newest
}

fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        winx::app_window::exe_path(pid).is_some()
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

/// Ends every process running `exe` and waits for it to be gone. Only that very file: never another build's app, or
/// the installed one.
fn end_running(exe: &Path) {
    #[cfg(windows)]
    {
        let name = exe.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for pid in winx::processes::pids_by_name(&name).unwrap_or_default() {
            if winx::app_window::exe_path(pid).is_some_and(|p| same_file(&p, exe)) {
                winx::app_window::terminate(pid);
                winx::processes::wait_for_exit(pid, Duration::from_secs(5));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = exe;
}

/// Ends what still runs from `dir`: a game or a tool the last scenario started would keep the folder from being
/// replaced.
fn end_programs_in(dir: &Path) {
    for exe in files(dir).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))) {
        end_running(&exe);
    }
}

/// Every file under `dir`.
fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let mut dirs = vec![dir.to_path_buf()];
    let mut found = Vec::new();
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(t) if t.is_dir() => dirs.push(entry.path()),
                Ok(_) => found.push(entry.path()),
                Err(_) => {}
            }
        }
    }
    found.into_iter()
}

fn same_file(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase();
    norm(a) == norm(b)
}

fn git_toplevel(dir: &Path) -> anyhow::Result<PathBuf> {
    let output = Command::new("git").args(["rev-parse", "--show-toplevel"]).current_dir(dir).output()?;
    if !output.status.success() {
        bail!("not in a git repo");
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
}

fn remove(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("removing {}", path.display())),
    }
}

fn copy_dir(from: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0;
    let mut dirs = vec![path.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => dirs.push(entry.path()),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

#[allow(clippy::cast_precision_loss)]
fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

/// One line of progress, as it happens (a check runs for a while).
fn line(text: &str) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{text}").ok();
    out.flush().ok();
}
