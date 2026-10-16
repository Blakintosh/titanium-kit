use std::io::Write;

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
