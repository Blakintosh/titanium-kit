use std::io::Write;
use std::time::Duration;

use super::*;
use crate::config::UpdateConfig;
use crate::state::{AppUpdater, UpdateEffect, UpdateEvent, UpdateState};

fn make_zip(path: &Path, entries: &[(&str, &[u8])]) -> String {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    feed::sha256_hex(path).unwrap()
}

fn file_url(path: &Path) -> String {
    format!("file:///{}", path.display().to_string().replace('\\', "/"))
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    io: AppUpdateIo,
}

/// A BO3 folder with `BlackOps3.exe` and Apex running from `bin\Apex.exe`.
fn fixture(current: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let bo3 = root.join("BO3");
    std::fs::create_dir_all(bo3.join("bin").join("extra")).unwrap();
    std::fs::write(bo3.join("BlackOps3.exe"), "game").unwrap();
    std::fs::write(bo3.join("bin").join("Apex.exe"), "old exe").unwrap();
    std::fs::write(bo3.join("bin").join("extra").join("helper.dll"), "old dll").unwrap();
    let mut config = UpdateConfig::new("apex", "Apex", "Blakintosh/apex", current, "bin/Apex.exe")
        .with_bundle_files(&["bin/Apex.exe", "bin/extra/helper.dll"])
        .with_exe_path(&bo3.join("bin").join("Apex.exe"))
        .with_log_folder(&root.join("data"))
        .with_download_folder(&root.join("downloads"));
    config.feed_override = None;
    Fixture { _dir: dir, root, io: AppUpdateIo::new(config) }
}

impl Fixture {
    fn read(&self, relative: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join("BO3").join(relative)).ok()
    }

    fn feed(&mut self, version: &str, entries: &[(&str, &[u8])], digest_override: Option<&str>) {
        let zip = self.root.join(format!("src-{version}.zip"));
        let digest = make_zip(&zip, entries);
        let digest = digest_override.map_or(digest, String::from);
        let json = format!(
            r#"{{"tag_name":"v{version}","html_url":"https://github.com/Blakintosh/apex/releases/tag/v{version}","body":"- Faster",
            "assets":[{{"name":"apex-{version}-win-x64.zip","browser_download_url":"{}","size":10,"digest":"sha256:{digest}"}}]}}"#,
            file_url(&zip)
        );
        let feed = self.root.join("feed.json");
        std::fs::write(&feed, json).unwrap();
        self.io.config.feed_override = Some(file_url(&feed));
    }

    /// Runs the reducer and the effects to quiescence, as the app's entity would.
    fn drive(&self, model: AppUpdater, events: Vec<UpdateEvent>) -> (AppUpdater, Vec<UpdateEffect>) {
        let mut model = model;
        let mut queue: std::collections::VecDeque<UpdateEvent> = events.into();
        let mut seen = Vec::new();
        while let Some(event) = queue.pop_front() {
            let (next, effects) = model.reduce(event);
            model = next;
            for effect in effects {
                seen.push(effect.clone());
                self.io.run(effect, &mut |e| queue.push_back(e));
            }
        }
        (model, seen)
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.root.join("data").join("updates.log")).unwrap_or_default()
    }
}

#[test]
fn only_from_a_bo3_bin_folder() {
    let fx = fixture("1.0.0");
    assert_eq!(fx.io.blocked_reason(), None);
    assert_eq!(fx.io.bo3_root(), fx.root.join("BO3"));

    let mut elsewhere = fixture("1.0.0");
    elsewhere.io.config.exe_path = elsewhere.root.join("target").join("debug").join("Apex.exe");
    assert_eq!(elsewhere.io.blocked_reason().as_deref(), Some("This copy isn't in a Black Ops III bin folder, so it can't update itself."));

    let mut not_bo3 = fixture("1.0.0");
    std::fs::remove_file(not_bo3.root.join("BO3").join("BlackOps3.exe")).unwrap();
    assert!(not_bo3.io.blocked_reason().is_some());
    std::fs::create_dir_all(not_bo3.root.join("BO3").join("share")).unwrap();
    assert_eq!(not_bo3.io.blocked_reason(), None, "the Mod Tools' share folder counts");
    not_bo3.io.config.exe_path = PathBuf::new();
    assert_eq!(not_bo3.io.blocked_reason().as_deref(), Some("Apex can't tell where it's running from, so it can't update itself."));
}

#[test]
fn check_download_install_now_from_a_file_feed() {
    let mut fx = fixture("1.2.0");
    fx.feed("1.3.0", &[("bin/Apex.exe", b"new exe"), ("bin/extra/helper.dll", b"new dll")], None);
    let model = AppUpdater::new("Apex", "1.2.0", fx.io.blocked_reason());
    let (model, _) = fx.drive(model, vec![UpdateEvent::Check { user_asked: true }]);
    assert_eq!(model.state(), UpdateState::Ready);
    assert_eq!(model.notes(), "• Faster");
    let (model, effects) = fx.drive(model, vec![UpdateEvent::InstallNow]);
    assert_eq!(model.state(), UpdateState::Installed);
    assert!(effects.contains(&UpdateEffect::RequestRestart));
    assert_eq!(fx.read("bin/Apex.exe").as_deref(), Some("new exe"));
    assert_eq!(fx.read("bin/Apex.exe.old").as_deref(), Some("old exe"));
    assert_eq!(fx.read("bin/extra/helper.dll").as_deref(), Some("new dll"));

    // Boot after the relaunch: the .old files go.
    fx.io.finish_previous_update(Some("4294967294"));
    assert_eq!(fx.read("bin/Apex.exe.old"), None);
    assert_eq!(fx.read("bin/extra/helper.dll.old"), None);
}

#[test]
fn up_to_date_and_failed_check() {
    let mut fx = fixture("1.3.0");
    fx.feed("1.3.0", &[("bin/Apex.exe", b"x")], None);
    let (model, _) = fx.drive(AppUpdater::new("Apex", "1.3.0", None), vec![UpdateEvent::Check { user_asked: false }]);
    assert_eq!(model.state(), UpdateState::UpToDate);

    fx.io.config.feed_override = Some(file_url(&fx.root.join("missing.json")));
    let (model, _) = fx.drive(AppUpdater::new("Apex", "1.3.0", None), vec![UpdateEvent::Check { user_asked: true }]);
    assert_eq!(model.state(), UpdateState::CheckFailed);
    assert_eq!(model.menu_status(), "Couldn't check · can't reach GitHub");
    assert!(fx.log().contains("] Apex 1.3.0: Check failed: GitHub couldn't be reached. Check your connection. ("), "{}", fx.log());
}

#[test]
fn digest_must_match() {
    let mut fx = fixture("1.0.0");
    fx.feed("1.1.0", &[("bin/Apex.exe", b"x")], Some(&"00".repeat(32)));
    let (model, _) = fx.drive(AppUpdater::new("Apex", "1.0.0", None), vec![UpdateEvent::Check { user_asked: false }]);
    assert_eq!(model.state(), UpdateState::DownloadFailed);
    assert_eq!(model.detail(), "The download didn't match its checksum, so it wasn't kept.");
    assert_eq!(std::fs::read_dir(fx.root.join("downloads")).unwrap().count(), 0);
    assert!(fx.log().contains("Download failed: The download didn't match its checksum, so it wasn't kept."));
}

#[test]
fn bundle_rules() {
    let mut fx = fixture("1.0.0");
    fx.feed("1.1.0", &[("bin/other.exe", b"x")], None);
    let (model, _) = fx.drive(AppUpdater::new("Apex", "1.0.0", None), vec![UpdateEvent::Check { user_asked: false }]);
    assert_eq!(model.detail(), "The download doesn't contain bin/Apex.exe.");

    let mut fx = fixture("1.0.0");
    fx.feed("1.1.0", &[("bin/Apex.exe", b"x"), ("../../evil.dll", b"x")], None);
    let (model, _) = fx.drive(AppUpdater::new("Apex", "1.0.0", None), vec![UpdateEvent::Check { user_asked: false }]);
    assert_eq!(model.detail(), "The download has files outside the Black Ops III folder.");
}

#[test]
fn swap_refuses_files_it_didnt_install() {
    let fx = fixture("1.0.0");
    std::fs::write(fx.root.join("BO3").join("bin").join("other.dll"), "treyarch").unwrap();
    let zip = fx.root.join("b.zip");
    make_zip(&zip, &[("bin/Apex.exe", b"new"), ("bin/other.dll", b"mine")]);
    assert_eq!(fx.io.swap(&zip).as_deref(), Some("The update would replace other.dll, which Apex didn't install. Nothing was changed."));
    assert_eq!(fx.read("bin/Apex.exe").as_deref(), Some("old exe"));
    assert_eq!(fx.read("bin/Apex.exe.new"), None);
}

#[test]
fn swap_rolls_back_on_failure() {
    let fx = fixture("1.0.0");
    // A folder in the way of the second file's .new (Windows refuses it as access denied, as .NET does): the first
    // file must be put back.
    std::fs::create_dir_all(fx.root.join("BO3").join("bin").join("extra").join("helper.dll.new").join("x")).unwrap();
    let zip = fx.root.join("b.zip");
    make_zip(&zip, &[("bin/Apex.exe", b"new"), ("bin/extra/helper.dll", b"new dll")]);
    assert_eq!(fx.io.swap(&zip).as_deref(), Some("Apex can't write to its folder in Black Ops III. Nothing was changed."));
    assert_eq!(fx.read("bin/Apex.exe").as_deref(), Some("old exe"));
    assert_eq!(fx.read("bin/Apex.exe.new"), None);
    assert_eq!(fx.read("bin/extra/helper.dll").as_deref(), Some("old dll"));
    assert!(fx.log().contains("Install failed: "));
}

#[test]
fn install_on_close_swaps_at_exit() {
    let mut fx = fixture("1.0.0");
    fx.feed("1.1.0", &[("bin/Apex.exe", b"new exe")], None);
    let (model, _) = fx.drive(AppUpdater::new("Apex", "1.0.0", None), vec![UpdateEvent::Check { user_asked: false }]);
    let (model, _) = fx.drive(model, vec![UpdateEvent::InstallOnClose(true)]);
    assert_eq!(model.state(), UpdateState::InstallOnClose);
    assert_eq!(fx.read("bin/Apex.exe").as_deref(), Some("old exe"));
    fx.drive(model, vec![UpdateEvent::Exit]);
    assert_eq!(fx.read("bin/Apex.exe").as_deref(), Some("new exe"));
}

#[test]
fn finish_leaves_a_dev_copy_alone() {
    let mut fx = fixture("1.0.0");
    std::fs::write(fx.root.join("BO3").join("bin").join("Apex.exe.old"), "x").unwrap();
    fx.io.config.exe_path = fx.root.join("elsewhere").join("Apex.exe");
    fx.io.finish_previous_update(None);
    assert!(fx.read("bin/Apex.exe.old").is_some());
}

// ── Local HTTP, for the feed and download paths (AP-UPD-02, -03, -06). Nothing here reaches GitHub. ─────────────

/// A local server on 127.0.0.1 that answers each connection with the next raw response, and sends each request's
/// head (its header lines) down the channel.
fn serve(responses: Vec<Vec<u8>>) -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed.json", listener.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for response in responses {
            let Ok((mut stream, _)) = listener.accept() else { return };
            tx.send(read_head(&stream)).ok();
            stream.write_all(&response).ok();
        }
    });
    (url, rx)
}

/// A server that reads the request and then never answers, for the timeout.
#[allow(clippy::disallowed_methods, reason = "a test server that holds its connection open on purpose")]
fn serve_silent() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed.json", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            read_head(&stream);
            std::thread::sleep(Duration::from_secs(3));
        }
    });
    url
}

fn read_head(stream: &std::net::TcpStream) -> String {
    use std::io::BufRead as _;
    let mut reader = std::io::BufReader::new(stream);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        head.push_str(&line);
    }
    head
}

fn http(status: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body);
    out
}

/// A closed port on 127.0.0.1: connecting to it is refused at once.
fn refused_url() -> String {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    format!("http://127.0.0.1:{port}/feed.json")
}

fn hex_sha256(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn io_for(feed: &str) -> AppUpdateIo {
    let mut config = UpdateConfig::new("apex", "Apex", "Blakintosh/apex", "1.0.0", "bin/Apex.exe");
    config.feed_override = Some(feed.into());
    AppUpdateIo::new(config)
}

/// An updater whose downloads go to `folder`.
fn io_downloading_to(folder: &Path) -> AppUpdateIo {
    AppUpdateIo::new(UpdateConfig::new("apex", "Apex", "Blakintosh/apex", "1.0.0", "bin/Apex.exe").with_download_folder(folder))
}

fn release_of(version: &str, url: &str, digest: Option<&str>, size: u64) -> Release {
    Release {
        version: version.into(),
        page_url: "https://github.com/Blakintosh/apex/releases/tag/v1.1.0".into(),
        notes_preview: None,
        bundle_name: format!("apex-{version}-win-x64.zip"),
        bundle_url: url.into(),
        bundle_size: size,
        digest: digest.map(str::to_string),
        installer_url: None,
    }
}

#[test]
fn ap_upd_02_the_feed_is_asked_with_github_headers() {
    let (url, heads) = serve(vec![http("200 OK", br#"{"tag_name":"v1.0.0"}"#)]);
    let release = io_for(&url).fetch_latest().expect("the same version is up to date, not an error");
    assert_eq!(release.version, "1.0.0");
    let head = heads.recv().unwrap().to_ascii_lowercase();
    assert!(head.contains("user-agent: apex/1.0.0\r\n"), "{head}");
    assert!(head.contains("accept: application/vnd.github+json\r\n"), "{head}");
}

#[test]
fn ap_upd_02_the_feed_read_gives_up_on_the_timeout() {
    assert_eq!(FEED_TIMEOUT, Duration::from_secs(15));
    let url = serve_silent();
    let started = std::time::Instant::now();
    let result = feed::read_feed(&url, "apex/1.0.0", Duration::from_millis(300));
    assert!(matches!(result, Err(FetchError::Timeout)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn ap_upd_03_each_check_failure_says_what_it_says() {
    let not_found = check_failure(FetchError::Status(404));
    assert_eq!((not_found.message.as_str(), not_found.brief.as_str()), ("No release has been published yet.", "no release published yet"));
    for code in [403, 429] {
        let limited = check_failure(FetchError::Status(code));
        assert_eq!(limited.message, "GitHub is limiting requests. Try again in a while.");
        assert_eq!(limited.brief, "GitHub is limiting requests");
    }
    let other = check_failure(FetchError::Status(500));
    assert_eq!((other.message.as_str(), other.brief.as_str()), ("GitHub answered 500. Try again in a while.", "GitHub answered 500"));
    let timed_out = check_failure(FetchError::Timeout);
    assert_eq!((timed_out.message.as_str(), timed_out.brief.as_str()), ("GitHub didn't answer in time.", "GitHub didn't answer"));
    assert_eq!(timed_out.cause.as_deref(), Some("timed out"));
    for unreachable in [FetchError::BadUrl, FetchError::Io("refused".into())] {
        let gone = check_failure(unreachable);
        assert_eq!(gone.message, "GitHub couldn't be reached. Check your connection.");
        assert_eq!(gone.brief, "can't reach GitHub");
    }
}

#[test]
fn ap_upd_03_the_feed_statuses_reach_the_check_over_http() {
    let (url, _) = serve(vec![http("404 Not Found", b"{}")]);
    assert_eq!(io_for(&url).fetch_latest().unwrap_err().message, "No release has been published yet.");
    let (url, _) = serve(vec![http("429 Too Many Requests", b"{}")]);
    assert_eq!(io_for(&url).fetch_latest().unwrap_err().message, "GitHub is limiting requests. Try again in a while.");
    let (url, _) = serve(vec![http("403 Forbidden", b"{}")]);
    assert_eq!(io_for(&url).fetch_latest().unwrap_err().brief, "GitHub is limiting requests");
    let (url, _) = serve(vec![http("503 Service Unavailable", b"{}")]);
    assert_eq!(io_for(&url).fetch_latest().unwrap_err().message, "GitHub answered 503. Try again in a while.");
    let (url, _) = serve(vec![http("200 OK", b"not json")]);
    assert_eq!(io_for(&url).fetch_latest().unwrap_err().message, "GitHub's answer couldn't be read.");
    let err = io_for(&refused_url()).fetch_latest().unwrap_err();
    assert_eq!((err.message.as_str(), err.brief.as_str()), ("GitHub couldn't be reached. Check your connection.", "can't reach GitHub"));
}

#[test]
fn ap_upd_06_a_matching_earlier_download_is_reused_without_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let io = io_downloading_to(dir.path());
    let zip = dir.path().join("src.zip");
    let digest = make_zip(&zip, &[("bin/Apex.exe", b"new")]);
    let kept = dir.path().join("apex-1.1.0-win-x64.zip");
    std::fs::rename(&zip, &kept).unwrap();
    // The URL is refused: the reused file is the only way this succeeds.
    let release = release_of("1.1.0", &refused_url(), Some(&digest), 3);
    assert_eq!(io.download(&release, &mut |_, _| {}), Ok(kept));
}

#[test]
fn ap_upd_06_a_bundle_without_a_checksum_is_refused_before_any_download() {
    let dir = tempfile::tempdir().unwrap();
    let io = io_downloading_to(dir.path());
    let err = io.download(&release_of("1.1.0", &refused_url(), None, 3), &mut |_, _| {}).unwrap_err();
    assert_eq!(err.message, "apex-1.1.0-win-x64.zip has no checksum, so it can't be installed.");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn ap_upd_06_an_unreadable_zip_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let io = io_downloading_to(dir.path());
    let body = b"this is not a zip file".to_vec();
    let (url, _) = serve(vec![http("200 OK", &body)]);
    let release = release_of("1.1.0", &url, Some(&hex_sha256(&body)), body.len() as u64);
    let err = io.download(&release, &mut |_, _| {}).unwrap_err();
    assert_eq!(err.message, "The download isn't a readable zip.");
}

#[test]
fn ap_upd_06_a_bundle_http_status_is_reported_as_the_download_failure() {
    let dir = tempfile::tempdir().unwrap();
    let io = io_downloading_to(dir.path());
    let (url, _) = serve(vec![http("404 Not Found", b"{}")]);
    let err = io.download(&release_of("1.1.0", &url, Some(&"ab".repeat(32)), 2), &mut |_, _| {}).unwrap_err();
    assert_eq!((err.title.as_str(), err.message.as_str()), ("Couldn't download the update", "GitHub answered 404. Try again in a while."));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "no partial file is left");
}

#[test]
fn ap_upd_06_a_stopped_download_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let io = io_downloading_to(dir.path());
    // Promises 1000 bytes, sends 10, closes.
    let (url, _) = serve(vec![b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n0123456789".to_vec()]);
    let err = io.download(&release_of("1.1.0", &url, Some(&"ab".repeat(32)), 1000), &mut |_, _| {}).unwrap_err();
    assert_eq!(err.message, "The download stopped. Check your connection and try again.");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "the .part file is removed");
}

#[test]
fn ap_upd_06_progress_is_reported_every_64_kb_and_at_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("src.bin");
    std::fs::write(&source, vec![7u8; 200 * 1024]).unwrap();
    let mut out = std::fs::File::create(dir.path().join("out.bin")).unwrap();
    let mut seen = Vec::new();
    feed::download_to(&Location::File(source), &mut out, "apex/1.0.0", 0, &mut |received, total| seen.push((received, total))).unwrap();
    // Reads come in 80 KB pieces and a report needs 64 KB since the last one. The last piece adds only 40 KB, so
    // there is no report until the closing one.
    let total = 200 * 1024;
    assert_eq!(seen, vec![(81_920, total), (163_840, total), (total, total)]);
}

#[test]
fn ap_upd_06_a_zip_with_an_outside_path_or_no_exe_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("evil.zip");
    make_zip(&zip, &[("bin/Apex.exe", b"x"), ("../evil.dll", b"x")]);
    assert_eq!(feed::validate_bundle(&zip, "bin/Apex.exe"), Err(BundleProblem::OutsideFolder));
    let no_exe = dir.path().join("noexe.zip");
    make_zip(&no_exe, &[("bin/other.exe", b"x")]);
    assert_eq!(feed::validate_bundle(&no_exe, "bin/Apex.exe"), Err(BundleProblem::MissingExe));
}

#[test]
fn ap_upd_fix_swap_refuses_parent_folder_entries() {
    let fx = fixture("1.0.0");
    // `..` in an entry must not climb out of the BO3 folder, even though the download check already refuses it.
    let zip = fx.root.join("escape.zip");
    make_zip(&zip, &[("bin/Apex.exe", b"new"), ("../outside.dll", b"x")]);
    assert_eq!(fx.io.swap(&zip).as_deref(), Some("The update has files outside the Black Ops III folder. Nothing was changed."));
    assert_eq!(fx.read("bin/Apex.exe").as_deref(), Some("old exe"));
    assert!(!fx.root.join("outside.dll").exists());
}

#[test]
fn ap_upd_15_the_exe_installs_under_the_running_name() {
    let mut fx = fixture("1.0.0");
    // The bundle's exe is `bin/Apex.exe`, but this copy runs as `bin/asseteditor_modtools.exe`.
    let running = fx.root.join("BO3").join("bin").join("asseteditor_modtools.exe");
    std::fs::write(&running, "old exe").unwrap();
    fx.io.config.exe_path = running.clone();
    let zip = fx.root.join("b.zip");
    make_zip(&zip, &[("bin/Apex.exe", b"new exe")]);
    assert_eq!(fx.io.swap(&zip), None);
    assert_eq!(std::fs::read_to_string(&running).unwrap(), "new exe");
    assert_eq!(fx.read("bin/asseteditor_modtools.exe.old").as_deref(), Some("old exe"));
    assert_eq!(fx.read("bin/Apex.exe").as_deref(), Some("old exe"), "the bundle's own name is not touched");
}
