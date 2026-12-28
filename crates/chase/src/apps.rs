//! The apps Chase starts, and ending them again. It only ever ends what it started itself; anybody else's app that is
//! in the way is named in the error instead ([`others`]).
//!
//! - `check`, `golden` and `perf` hold theirs in a [`Group`], which ends all of it when dropped.
//! - `launch` and `hot` leave theirs running for later commands to find. Such an app announces the token it was
//!   launched with; one started by hand has none, and is left alone ([`ours`]).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, anyhow, bail};
use chase::protocol::{LAUNCH_ENV, Request, Response, Session, crash_file, session_file, sessions_dir};

/// How long an app may take to start, to answer or to quit before it counts as hung.
const HUNG_AFTER: Duration = Duration::from_secs(30);
/// `ABOVE_NORMAL_PRIORITY_CLASS`: the app gets its turn while builds keep every core busy. What it starts runs as usual.
#[cfg(windows)]
const PRIORITY: u32 = 0x8000;

/// Programs that end together, with everything they started (a game, a tool): when this is dropped, or when Chase dies.
pub struct Group {
    #[cfg(windows)]
    job: winx::jobs::JobObject,
}

impl Group {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Group {
            #[cfg(windows)]
            job: winx::jobs::JobObject::new(winx::jobs::OnClose::Kill)?,
        })
    }

    pub fn spawn(&self, command: &mut Command) -> anyhow::Result<Child> {
        #[cfg(windows)]
        return Ok(self.job.spawn(command, PRIORITY)?);
        #[cfg(not(windows))]
        return Ok(command.spawn()?);
    }
}

#[cfg(windows)]
impl Drop for Group {
    fn drop(&mut self) {
        let running = self.job.process_ids().unwrap_or_default();
        self.job.terminate(1).ok();
        // Until each is really gone its exe can't be deleted, and the next run replaces the data folder.
        for pid in running {
            winx::processes::wait_for_exit(pid, HUNG_AFTER);
        }
    }
}

/// An app this command started, with its probe answering.
pub struct Running {
    child: Child,
    session: Session,
}

impl Running {
    /// Starts `command` and waits for its first frame. Without a `group` it outlives this command. When it doesn't
    /// come up it is ended, and the error says what it said.
    pub fn start(command: &mut Command, group: Option<&Group>) -> anyhow::Result<Running> {
        let program = PathBuf::from(command.get_program());
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let token = format!("{}-{}", std::process::id(), since_epoch.as_nanos());
        // The app mustn't hold this command's pipes: a caller capturing chase's output (`out=$(chase launch …)`)
        // would otherwise wait for the app to exit. What it says before its probe is up goes to a file instead, for
        // when the probe never comes.
        std::fs::create_dir_all(sessions_dir())?;
        let said = sessions_dir().join("last-launch.txt");
        let stderr = std::fs::File::create(&said).with_context(|| format!("creating {}", said.display()))?;
        command.env(LAUNCH_ENV, &token).stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(PRIORITY);
            winx::processes::keep_std_handles_private();
        }
        let mut child = match group {
            Some(group) => group.spawn(command),
            None => command.spawn().map_err(Into::into),
        }
        .with_context(|| format!("starting {}", program.display()))?;
        match first_frame(&mut child, &token) {
            Ok(session) => {
                std::fs::write(sessions_dir().join("current"), serde_json::to_vec(&session)?)?;
                Ok(Running { child, session })
            }
            Err(why) => {
                child.kill().ok();
                child.wait().ok();
                let output = std::fs::read_to_string(&said).unwrap_or_default();
                bail!("{} (process {}) didn't start: {why:#}\n{}{}", program.display(), child.id(), output.trim(), others([program.as_path()]))
            }
        }
    }

    pub fn pid(&self) -> u32 {
        self.session.pid
    }

    pub fn send(&self, request: Request) -> anyhow::Result<String> {
        ask(&self.session, &request)
    }

    /// Asks it to quit. An error if it hangs, crashes or fails on the way out.
    pub fn quit(mut self) -> anyhow::Result<()> {
        close(&self.session)?;
        // Said again for the systems where `close` can't read it.
        let status = self.child.wait().context("waiting for the app to quit")?;
        if !status.success() {
            bail!("the app failed as it quit ({status})");
        }
        Ok(())
    }
}

/// Waits for the app launched with `token` to announce itself and draw.
fn first_frame(child: &mut Child, token: &str) -> anyhow::Result<Session> {
    let started = Instant::now();
    let file = session_file(child.id());
    loop {
        if let Some(session) = std::fs::read(&file).ok().and_then(|bytes| Session::launched_with(&bytes, token)) {
            ask(&session, &Request::Wait)?;
            return Ok(session);
        }
        if let Some(status) = child.try_wait().context("watching the app start")? {
            bail!("it ended at once ({status})");
        }
        if started.elapsed() > HUNG_AFTER {
            bail!("its probe didn't answer within {} s, so it was ended", HUNG_AFTER.as_secs());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The process `chase launch` started last.
pub fn current_pid() -> anyhow::Result<u32> {
    Ok(current()?.pid)
}

fn current() -> anyhow::Result<Session> {
    let launched = std::fs::read(sessions_dir().join("current")).context("no chase session; run `chase launch` first")?;
    still_there(&serde_json::from_slice(&launched).context("reading the current session; run `chase launch` again")?)
}

/// What the process now says it is, when it is still the one that was launched: another app may have got its id since.
fn still_there(launched: &Session) -> anyhow::Result<Session> {
    let announced = std::fs::read(session_file(launched.pid)).ok();
    announced
        .zip(launched.launch.as_deref())
        .and_then(|(bytes, token)| Session::launched_with(&bytes, token))
        // One that has ended leaves its announcement, and another app may be listening on its port by now.
        .filter(|session| !cfg!(windows) || ours(session))
        .context("the last launched session is gone; run `chase launch` again")
}

/// Sends to the session `chase launch` started last.
pub fn send(request: Request) -> anyhow::Result<String> {
    ask(&current()?, &request)
}

/// `chase quit`: returns once the app has gone, and fails if it hung or crashed on the way out.
pub fn quit_current() -> anyhow::Result<String> {
    close(&current()?)?;
    Ok("quit".into())
}

/// Quits the apps Chase left running from `exe`, and tidies away the sessions that are over.
pub fn stop_ours(exe: &Path) {
    let files = std::fs::read_dir(sessions_dir()).into_iter().flatten().flatten().map(|entry| entry.path());
    for file in files.filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let Some(session) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Session>(&b).ok()) else { continue };
        match exe_of(session.pid) {
            None => forget(session.pid),
            Some(running) if same_file(&running, exe) && ours(&session) => drop(close(&session)),
            Some(_) => {}
        }
    }
}

/// Asks the app to quit and waits until it has; an error if it failed on the way out. One that won't quit, or that
/// crashed and is held open by its message, is ended if it's ours.
fn close(session: &Session) -> anyhow::Result<()> {
    // Held from before it's asked, so how it ended can still be read once it's gone.
    #[cfg(windows)]
    let process = winx::processes::Watched::open(session.pid).ok();
    let asked = ask(session, &Request::Quit);
    #[cfg(windows)]
    let code = asked.is_ok().then(|| process?.exit_code_within(HUNG_AFTER)).flatten();
    #[cfg(not(windows))]
    let code = None::<u32>;
    let crash = crash(session.pid);
    let hung = exe_of(session.pid).is_some();
    if hung && !end(session) {
        bail!("the app (process {}) didn't quit; Chase didn't start it, so it was left running", session.pid);
    }
    forget(session.pid);
    if let Some(crash) = crash {
        return Err(crash);
    }
    asked?;
    if hung {
        bail!("the app didn't quit within {} s, so it was ended", HUNG_AFTER.as_secs());
    }
    match code {
        Some(0) => Ok(()),
        Some(code) => bail!("the app failed as it quit (exit code {code})"),
        None if cfg!(windows) => bail!("the app ended, but how it ended couldn't be read"),
        None => Ok(()),
    }
}

/// Whether this session's process is running and Chase launched it: it announced a launch, and the process was already running then. One
/// that started later only got the same id.
fn ours(session: &Session) -> bool {
    #[cfg(windows)]
    {
        let announced = std::fs::metadata(session_file(session.pid)).and_then(|m| m.modified()).ok();
        let started = winx::processes::start_time(session.pid).ok();
        let running = exe_of(session.pid).is_some();
        running && session.launch.is_some() && started.zip(announced).is_some_and(|(started, announced)| started <= announced)
    }
    #[cfg(not(windows))]
    {
        let _ = session;
        false
    }
}

/// Ends the session's app if it's ours, and says whether it did.
fn end(session: &Session) -> bool {
    if !ours(session) {
        return false;
    }
    #[cfg(windows)]
    {
        winx::app_window::terminate(session.pid);
        winx::processes::wait_for_exit(session.pid, HUNG_AFTER);
    }
    true
}

fn forget(pid: u32) {
    std::fs::remove_file(session_file(pid)).ok();
    std::fs::remove_file(crash_file(pid)).ok();
}

/// The app's panic, if that is why it stopped answering.
fn crash(pid: u32) -> Option<anyhow::Error> {
    std::fs::read_to_string(crash_file(pid)).ok().map(|said| anyhow!("the app crashed: {said}"))
}

fn ask(session: &Session, request: &Request) -> anyhow::Result<String> {
    exchange(session, request).map_err(|error| match crash(session.pid) {
        // Ended here: a message box may be holding it open.
        Some(crash) => {
            end(session);
            crash
        }
        None if error.downcast_ref::<std::io::Error>().is_some() => {
            anyhow!("session {} isn't answering (closed?); run `chase launch` again", session.pid)
        }
        None => error,
    })
}

fn exchange(session: &Session, request: &Request) -> anyhow::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", session.port))?;
    // Short, so a crash shows at once and not when the wait is over.
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    writeln!(stream, "{}", serde_json::to_string(request)?)?;
    let (mut reader, mut line, asked) = (BufReader::new(stream), Vec::new(), Instant::now());
    while let Err(error) = reader.read_until(b'\n', &mut line) {
        let waiting = matches!(error.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock);
        if !waiting || crash_file(session.pid).exists() || asked.elapsed() > HUNG_AFTER {
            return Err(error.into());
        }
    }
    match serde_json::from_slice::<Response>(&line).context("reading the probe's reply")? {
        Response::Ok { text } => Ok(text),
        Response::Err { message } => Err(anyhow!(message)),
    }
}

/// Who is running one of `exes`, as the end of an error about something they may be in the way of. Empty when nobody is.
pub fn others<'a>(exes: impl IntoIterator<Item = &'a Path>) -> String {
    let running: Vec<String> = exes
        .into_iter()
        .flat_map(|exe| {
            let name = exe.file_name().unwrap_or_default().to_string_lossy().into_owned();
            running(exe).into_iter().map(move |pid| format!("{name} (process {pid})"))
        })
        .collect();
    if running.is_empty() {
        return String::new();
    }
    format!("\nstill running, and left alone: {}. Close it if it's in the way, then try again", running.join(", "))
}

/// The processes running exactly `exe`.
fn running(exe: &Path) -> Vec<u32> {
    #[cfg(windows)]
    {
        let name = exe.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let named = winx::processes::pids_by_name(&name).unwrap_or_default();
        named.into_iter().filter(|&pid| exe_of(pid).is_some_and(|p| same_file(&p, exe))).collect()
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Vec::new()
    }
}

/// What process `pid` runs, or `None` once it has ended.
fn exe_of(pid: u32) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        winx::app_window::exe_path(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase();
    norm(a) == norm(b)
}

#[cfg(windows)]
#[cfg(test)]
mod tests {
    use super::*;

    fn ping(group: &Group) -> Child {
        let mut command = Command::new("ping");
        group.spawn(command.args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null())).unwrap()
    }

    fn announce(pid: u32, port: u16, launch: Option<&str>) {
        Session { pid, port, target: "app".into(), launch: launch.map(Into::into) }.announce().unwrap();
    }

    #[test]
    fn only_an_app_chase_launched_is_ended() {
        let group = Group::new().unwrap();
        let [mut launched, mut by_hand, mut reused] = [ping(&group), ping(&group), ping(&group)];
        // A probe that hangs up on everybody, so nothing quits when asked.
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        std::thread::spawn(move || probe.incoming().for_each(drop));
        announce(launched.id(), port, Some("token"));
        announce(by_hand.id(), port, None);
        // A session that was over before this process got its id.
        announce(reused.id(), port, Some("token"));
        std::fs::File::options().write(true).open(session_file(reused.id())).unwrap().set_modified(UNIX_EPOCH).unwrap();

        // Nor is it taken for the last launch, when it got that one's process id.
        let last = Session { pid: by_hand.id(), port, target: "app".into(), launch: Some("token".into()) };
        assert!(still_there(&last).is_err(), "commands would go to an app somebody started by hand");
        // Nor is whoever listens on the port of one that has ended.
        let mut ended = ping(&group);
        ended.kill().unwrap();
        ended.wait().unwrap();
        announce(ended.id(), port, Some("token"));
        assert!(still_there(&Session { pid: ended.id(), ..last }).is_err(), "commands would go to a stranger");
        forget(ended.id());

        let exe = exe_of(launched.id()).unwrap();
        stop_ours(&exe);
        assert!(launched.try_wait().unwrap().is_some(), "the app Chase launched is still running");
        assert!(by_hand.try_wait().unwrap().is_none(), "ended an app somebody started by hand");
        assert!(reused.try_wait().unwrap().is_none(), "ended a process that only has an old session's id");
        assert!(others([exe.as_path()]).contains(&format!("(process {})", by_hand.id())));

        forget(by_hand.id());
        forget(reused.id());
        drop(group);
        assert!(by_hand.try_wait().unwrap().is_some(), "a group outlived its end");
    }

    /// Run by the test below as the app: answers its probe until it's asked to quit, then exits with `code`.
    fn be_the_app(code: i32) -> ! {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        announce(std::process::id(), port, std::env::var(LAUNCH_ENV).ok().as_deref());
        for stream in probe.incoming() {
            let mut stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
            writeln!(stream, "{}", serde_json::to_string(&Response::Ok { text: "done".into() }).unwrap()).unwrap();
            if matches!(serde_json::from_str(&line).unwrap(), Request::Quit) {
                break;
            }
        }
        std::process::exit(code)
    }

    #[test]
    fn an_app_that_fails_as_it_quits_is_reported() {
        const EXIT: &str = "CHASE_TEST_APP_EXIT";
        if let Ok(code) = std::env::var(EXIT) {
            be_the_app(code.parse().unwrap());
        }
        let group = Group::new().unwrap();
        for (code, clean) in [("0", true), ("3", false)] {
            let mut app = Command::new(std::env::current_exe().unwrap());
            app.args(["--exact", "apps::tests::an_app_that_fails_as_it_quits_is_reported"]).env(EXIT, code);
            let app = Running::start(&mut app, Some(&group)).unwrap();
            // Dropped first: how it ended is read without help from whoever started it, as `chase quit` does.
            let session = Session { launch: app.session.launch.clone(), target: "app".into(), ..app.session };
            drop(app.child);
            assert_eq!(close(&session).is_ok(), clean, "exit code {code}");
        }
    }
}
