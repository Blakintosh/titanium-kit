//! `chase`: see and drive a running Titanium app. See docs/rust/chase.md.
//!
//! ```text
//! chase launch story:button/kinds [--theme slate]
//! chase tree
//! chase shot ['#id'] [--out path.png]
//! chase click 'role:button "Build"'
//! chase key ctrl-b
//! chase type zm_castle
//! chase set theme light
//! chase wait
//! chase scroll ['#id'] [--by 600]
//! chase perf ['#id'] [--steps 240] [--delta 120]
//! chase perf run [gates.chase…] [--out report.txt]   the `gate` blocks in perf/*.chase against budgets.toml
//! chase hover 'role:button "Edit"'
//! chase drag '#split-reach-above' 0 60
//! chase pointer
//! chase query '#scrollbar'
//! chase run rust/scenarios/menus.chase
//! chase quit
//! chase check [scenario…]         every scenario in scenarios/, each in a fresh app (needs chase.toml)
//! chase golden [--accept]         the screens in every theme against the accepted frames
//! chase hot [to.chase] [--watch]  rebuild, restart, replay to a screen, screenshot
//! chase clean [--apply]           what build output is using the disk
//! chase window [--move x,y]       the app window as the user sees it
//! chase kit-index                 a grep-able index of GPUI Kit's public API
//! chase sweep [--out dir] [--themes graphite,light] [--only button/]   every story in every theme, one process
//! chase review <sweep> [<old-sweep>] [--port 8791]   a local page to compare sweeps and note what's wrong
//! ```

mod diff;
mod gate;
mod kit_index;
mod review;
mod runner;
mod scenario;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use chase::protocol::{Request, Response, Session, sessions_dir};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::stdout().lock();
    match run(&args) {
        Ok(text) => {
            writeln!(out, "{text}").ok();
            ExitCode::SUCCESS
        }
        Err(error) => {
            writeln!(std::io::stderr(), "chase: {error:#}").ok();
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> anyhow::Result<String> {
    let verb = args.first().map(String::as_str).unwrap_or("help");
    let rest = &args[args.len().min(1)..];
    let flag = |name: &str| rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).cloned();
    let positional: Vec<&String> = {
        let mut skip = false;
        rest.iter()
            .filter(|a| {
                if skip {
                    skip = false;
                    return false;
                }
                if a.starts_with("--") {
                    // Only these take a value; the rest (--watch, --accept, --apply…) are switches.
                    skip = ["--theme", "--out", "--by", "--steps", "--delta", "--keys", "--shots", "--move", "--themes", "--only", "--port"].contains(&a.as_str());
                    return false;
                }
                true
            })
            .collect()
    };
    let first = || positional.first().map(|s| s.to_string());

    match verb {
        "launch" => launch(
            &first().ok_or_else(|| anyhow!("launch what? e.g. story:button/kinds"))?,
            flag("--theme"),
            rest.iter().any(|a| a == "--fresh"),
        ),
        "tree" => send(Request::Tree),
        "shot" => {
            let out = flag("--out").unwrap_or_else(|| default_shot_path(first().as_deref()));
            send(Request::Shot { selector: first(), out })
        }
        "click" => send(Request::Click { selector: first().ok_or_else(|| anyhow!("click what?"))?, right: false }),
        "right" => send(Request::Click { selector: first().ok_or_else(|| anyhow!("right-click what?"))?, right: true }),
        "hover" => send(Request::Hover { selector: first().ok_or_else(|| anyhow!("hover over what?"))? }),
        "drag" => match positional.as_slice() {
            [from, dx, dy] => send(Request::Drag { from: from.to_string(), by: [dx.parse().context("dx")?, dy.parse().context("dy")?] }),
            _ => bail!("usage: chase drag <selector|x,y> <dx> <dy>"),
        },
        "key" => send(Request::Key { keys: positional.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ") }),
        "type" => send(Request::Type { text: positional.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ") }),
        "set" => match positional.as_slice() {
            [key, value] => send(Request::Set { key: key.to_string(), value: value.to_string() }),
            _ => bail!("usage: chase set <theme|story> <value>"),
        },
        "wait" => send(Request::Wait),
        "scroll" => {
            let delta = flag("--by").map(|s| s.parse()).transpose().context("--by")?.unwrap_or(600.0);
            send(Request::Scroll { selector: first(), delta })
        }
        "perf" if first().as_deref() == Some("run") => {
            let files: Vec<String> = positional.iter().skip(1).map(|s| s.to_string()).collect();
            runner::perf(&runner::Project::find()?, &files, flag("--out").as_deref(), rest.iter().any(|a| a == "--allow-debug"))
        }
        "perf" => {
            let steps = flag("--steps").map(|s| s.parse()).transpose().context("--steps")?.unwrap_or(240);
            let delta = flag("--delta").map(|s| s.parse()).transpose().context("--delta")?.unwrap_or(120.0);
            send(Request::Perf { selector: first(), steps, delta, keys: flag("--keys") })
        }
        "pointer" => send(Request::Pointer),
        "query" => send(Request::Query { selector: first().ok_or_else(|| anyhow!("query what?"))? }),
        "quit" => send(Request::Quit),
        "run" => {
            let shots = flag("--shots").map(|d| std::env::current_dir().map(|cwd| cwd.join(d))).transpose()?;
            scenario::run(&positional.iter().map(|s| s.to_string()).collect::<Vec<_>>(), shots.as_deref(), &send)
        }
        "check" => runner::check(&runner::Project::find()?, &positional.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
        "golden" => runner::golden(&runner::Project::find()?, rest.iter().any(|a| a == "--accept"), rest.iter().any(|a| a == "--compare")),
        "hot" => runner::hot(&runner::Project::find()?, first().as_deref(), flag("--theme").as_deref(), rest.iter().any(|a| a == "--watch")),
        "clean" => runner::clean(&runner::Project::find()?, rest.iter().any(|a| a == "--apply")),
        "window" => runner::window(flag("--move").as_deref()),
        "capture" => runner::capture(flag("--out").as_deref()),
        "kit-index" => kit_index::run(&std::env::current_dir()?),
        "diff" => match positional.as_slice() {
            [baseline, actual] => diff::run(baseline.as_ref(), actual.as_ref(), flag("--out").as_deref().map(std::path::Path::new)),
            _ => bail!("usage: chase diff <baseline-dir> <actual-dir> [--out dir]"),
        },
        "sweep" => sweep(flag("--out"), flag("--themes"), flag("--only")),
        "review" => {
            let port = flag("--port").map(|p| p.parse()).transpose().context("--port")?.unwrap_or(8791);
            match positional.as_slice() {
                [new] => review::run(new.as_ref(), None, port),
                [new, old] => review::run(new.as_ref(), Some(old.as_ref()), port),
                _ => bail!("usage: chase review <sweep> [<old-sweep>] [--port 8791]"),
            }
        }
        "tooltip" => send(Request::Tooltip),
        // double-click, middle, mouse-back/-forward, hold, key-down/-up, mouse-down/-move/-up and ctrl+click, shift+drag…
        other => match scenario::parse_input(other, &positional.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ")) {
            Ok(Some(request)) => send(request),
            Err(error) => Err(error),
            Ok(None) => Ok("usage: chase launch|tree|shot|click|right|hover|drag|key|type|set|wait|scroll|perf|pointer|query|tooltip|run|diff|sweep|review|quit|check|golden|hot|clean|window|capture|kit-index, plus double-click|middle|mouse-back|mouse-forward|hold|key-down|key-up|mouse-down|mouse-move|mouse-up and mods+click|drag (see docs/chase.md)".into()),
        },
    }
}

/// Runs the gallery beside chase with `--sweep` and waits: every story in every theme from one process.
fn sweep(out: Option<String>, themes: Option<String>, only: Option<String>) -> anyhow::Result<String> {
    let exe_dir = std::env::current_exe()?.parent().map(PathBuf::from).context("locating chase")?;
    let out = match out {
        Some(dir) => std::env::current_dir()?.join(dir),
        None => chase::shots_dir().join("sweep"),
    };
    std::fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;
    // Files from an earlier sweep stay (notes.json among them); sweep.json says which shots are this run's.
    let (manifest, error) = (out.join("sweep.json"), out.join("sweep-error.txt"));
    std::fs::remove_file(&manifest).ok();
    std::fs::remove_file(&error).ok();
    let mut command = std::process::Command::new(exe_dir.join(exe("titanium-story")));
    command.arg("--sweep").arg(&out);
    if let Some(themes) = themes {
        command.args(["--themes", &themes]);
    }
    if let Some(only) = only {
        command.args(["--only", &only]);
    }
    let status = command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status()?;
    if let Ok(message) = std::fs::read_to_string(&error) {
        bail!("{message}");
    }
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).with_context(|| format!("the gallery exited ({status}) without writing {}", manifest.display()))?)?;
    Ok(format!("{} shots in {} ms → {}", written["shots"].as_array().map_or(0, Vec::len), written["ms"], out.display()))
}

fn default_shot_path(selector: Option<&str>) -> String {
    let name = selector
        .map(|s| s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>())
        .map(|s| s.trim_matches('-').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "window".into());
    chase::shots_dir().join(format!("{name}.png")).to_string_lossy().into_owned()
}

/// Starts a target with the probe attached and waits for its first frame. `app` is the one `chase.toml` names.
/// `app` gets its `[data]` fixture first (`--fresh`: a new copy even when one is there).
fn launch(target: &str, theme: Option<String>, fresh: bool) -> anyhow::Result<String> {
    let exe_dir = std::env::current_exe()?.parent().map(PathBuf::from).context("locating chase")?;
    let (program, args, env) = if let Some(story) = target.strip_prefix("story:") {
        (exe_dir.join(exe("titanium-story")), vec!["--story".to_string(), story.to_string()], Vec::new())
    } else if target == "app" {
        let project = runner::Project::find()?;
        project.ensure_data(fresh)?;
        (project.app_exe()?, Vec::new(), project.env())
    } else {
        bail!("unknown target {target}; try app or story:<name>");
    };
    let mut args = args;
    if let Some(theme) = &theme {
        args.extend(["--theme".to_string(), theme.clone()]);
    }
    let started = Instant::now();
    let pid = spawn_with_probe(&program, &args, &env)?;
    Ok(format!("session {pid} · {target} · {} · first frame {} ms", theme.as_deref().unwrap_or("graphite"), started.elapsed().as_millis()))
}

/// Starts the app at `program` with `env` and waits for its probe, for the runner.
fn launch_app(program: &std::path::Path, env: &[(String, String)]) -> anyhow::Result<u32> {
    spawn_with_probe(program, &[], env)
}

fn spawn_with_probe(program: &std::path::Path, args: &[String], env: &[(String, String)]) -> anyhow::Result<u32> {
    let started = Instant::now();
    let spawned_at = std::time::SystemTime::now();
    let mut command = std::process::Command::new(program);
    command.args(args).envs(env.iter().map(|(k, v)| (k, v)));
    // The app outlives this command, so it mustn't hold this command's pipes: a caller capturing chase's output
    // (`out=$(chase launch …)`) would otherwise wait for the app to exit. What it says before its probe is up goes to
    // a file instead, for when the probe never comes.
    std::fs::create_dir_all(sessions_dir())?;
    let said = sessions_dir().join("last-launch.txt");
    let stderr = std::fs::File::create(&said).with_context(|| format!("creating {}", said.display()))?;
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(stderr);
    #[cfg(windows)]
    winx::processes::keep_std_handles_private();
    let mut child = command.spawn().with_context(|| format!("starting {}", program.display()))?;
    let session_file = sessions_dir().join(format!("{}.json", child.id()));
    // Windows reuses process ids, so a file left by an earlier session with the same id doesn't count: only one
    // written after this launch does.
    let fresh = |path: &std::path::Path| {
        std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|written| written >= spawned_at - Duration::from_secs(1))
    };
    while !fresh(&session_file) {
        let ended = child.try_wait().context("watching the app start")?;
        if ended.is_some() || started.elapsed() > Duration::from_secs(20) {
            child.kill().ok();
            let how = ended.map_or_else(|| "its probe didn't answer within 20 s, so it was ended".into(), |status| format!("it ended at once ({status})"));
            let output = std::fs::read_to_string(&said).unwrap_or_default();
            bail!("{} (process {}) didn't start: {how}\n{}", program.display(), child.id(), output.trim());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let session: Session = serde_json::from_slice(&std::fs::read(&session_file)?)?;
    std::fs::write(sessions_dir().join("current"), session.pid.to_string())?;
    request(&session, &Request::Wait)?;
    Ok(session.pid)
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

/// Sends to the session `chase launch` started last.
fn send(req: Request) -> anyhow::Result<String> {
    let dir = sessions_dir();
    let pid = std::fs::read_to_string(dir.join("current")).context("no chase session; run `chase launch` first")?;
    let bytes = std::fs::read(dir.join(format!("{}.json", pid.trim())))
        .context("the last launched session is gone; run `chase launch` again")?;
    let session: Session = serde_json::from_slice(&bytes)?;
    request(&session, &req).map_err(|error| match error.downcast_ref::<std::io::Error>() {
        Some(_) => anyhow!("session {} isn't answering (closed?); run `chase launch` again", session.pid),
        None => error,
    })
}

/// The app's panic, if that is why it stopped answering. It's ended here: a message box may be holding it open.
fn crashed(pid: u32) -> Option<anyhow::Error> {
    let said = std::fs::read_to_string(chase::protocol::crash_file(pid)).ok()?;
    #[cfg(windows)]
    winx::app_window::terminate(pid);
    Some(anyhow!("the app crashed: {said}"))
}

fn request(session: &Session, req: &Request) -> anyhow::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", session.port))?;
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    writeln!(stream, "{}", serde_json::to_string(req)?)?;
    let (mut reader, mut line, asked) = (BufReader::new(stream), Vec::new(), Instant::now());
    while let Err(error) = reader.read_until(b'\n', &mut line) {
        if !matches!(error.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) {
            return Err(crashed(session.pid).unwrap_or_else(|| error.into()));
        }
        if let Some(crash) = crashed(session.pid) {
            return Err(crash);
        }
        if asked.elapsed() > Duration::from_secs(30) {
            return Err(error.into());
        }
    }
    if line.is_empty() && let Some(crash) = crashed(session.pid) {
        return Err(crash);
    }
    match serde_json::from_slice::<Response>(&line).context("reading the probe's reply")? {
        Response::Ok { text } => Ok(text),
        Response::Err { message } => Err(anyhow!(message)),
    }
}
