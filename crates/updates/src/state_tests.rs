use super::*;
use crate::release::{CHECK_TITLE, Release};

fn release(version: &str) -> Release {
    Release {
        version: version.into(),
        page_url: "https://github.com/Blakintosh/apex/releases/tag/v1.3.0".into(),
        notes_preview: Some("• Faster".into()),
        bundle_name: format!("apex-{version}-win-x64.zip"),
        bundle_url: "https://x/b.zip".into(),
        bundle_size: 3 * 1_048_576,
        digest: Some("ab".repeat(32)),
        installer_url: None,
    }
}

fn run(model: &AppUpdater, events: impl IntoIterator<Item = UpdateEvent>) -> (AppUpdater, Vec<UpdateEffect>) {
    let mut model = model.clone();
    let mut all = Vec::new();
    for event in events {
        let (next, effects) = model.reduce(event);
        model = next;
        all.extend(effects);
    }
    (model, all)
}

fn updater() -> AppUpdater {
    AppUpdater::new("Apex", "1.2.0", None)
}

#[test]
fn idle_texts() {
    let m = updater();
    assert_eq!(m.state(), UpdateState::Idle);
    assert_eq!(m.menu_status(), "Version 1.2.0");
    assert_eq!((m.chip_text(), m.is_shown(), m.shows_check_now(), m.check_now_text()), ("", false, true, "Check now"));
    assert_eq!(m.result_text(), "");
}

#[test]
fn check_then_up_to_date() {
    let (m, fx) = run(&updater(), [UpdateEvent::Check { user_asked: true }]);
    assert_eq!((m.state(), fx), (UpdateState::Checking, vec![UpdateEffect::Fetch]));
    assert_eq!((m.menu_status().as_str(), m.result_text().as_str()), ("Checking…", "Checking for updates…"));
    assert!(!m.check_now_enabled());
    let (m, fx) = run(&m, [UpdateEvent::Checked(Ok(release("1.2.0")))]);
    assert_eq!((m.state(), fx.len()), (UpdateState::UpToDate, 0));
    assert_eq!(m.menu_status(), "Up to date · 1.2.0");
    assert_eq!(m.result_text(), "You're up to date · 1.2.0");
}

#[test]
fn failed_check_shows_only_when_asked() {
    let error = UpdateError::new(CHECK_TITLE, "GitHub didn't answer in time.").brief("GitHub didn't answer").cause("timed out");
    let (m, fx) = run(&updater(), [UpdateEvent::Check { user_asked: true }, UpdateEvent::Checked(Err(error.clone()))]);
    assert_eq!(m.state(), UpdateState::CheckFailed);
    assert_eq!(fx[1], UpdateEffect::Log("Check failed: GitHub didn't answer in time. (timed out)".into()));
    assert_eq!(m.menu_status(), "Couldn't check · GitHub didn't answer");
    assert_eq!(m.menu_status_tip(), Some("GitHub didn't answer in time."));
    assert_eq!(m.result_text(), "Couldn't check for updates. GitHub didn't answer in time.");
    assert_eq!(m.check_now_text(), "Retry");
    assert!(m.menu_shows_warning());

    // Automatic: logged, and an earlier up to date stays.
    let (up, _) = run(&updater(), [UpdateEvent::Check { user_asked: false }, UpdateEvent::Checked(Ok(release("1.0.0")))]);
    let (m, fx) = run(&up, [UpdateEvent::Check { user_asked: false }, UpdateEvent::Checked(Err(error))]);
    assert_eq!(m.state(), UpdateState::UpToDate);
    assert_eq!(fx[1], UpdateEffect::Log("Automatic check failed: GitHub didn't answer in time. (timed out)".into()));
    let (m, _) = run(&updater(), [UpdateEvent::Check { user_asked: false }, UpdateEvent::Checked(Err(UpdateError::new(CHECK_TITLE, "x")))]);
    assert_eq!(m.state(), UpdateState::Idle);
}

#[test]
fn download_ready_install_on_close_and_exit() {
    let (m, fx) = run(&updater(), [UpdateEvent::Check { user_asked: false }, UpdateEvent::Checked(Ok(release("1.3.0")))]);
    assert_eq!(m.state(), UpdateState::Downloading);
    assert_eq!(fx[1], UpdateEffect::Download(release("1.3.0")));
    assert_eq!((m.chip_text(), m.title().as_str()), ("Downloading…", "Downloading Apex 1.3.0…"));
    assert_eq!(m.detail(), "0.0 of 3.0 MB");
    let (m, _) = run(&m, [UpdateEvent::Progress { received: 1_572_864, total: 3 * 1_048_576 }]);
    assert_eq!((m.detail().as_str(), m.progress()), ("1.5 of 3.0 MB", Some(0.5)));
    assert_eq!(m.menu_status(), "Downloading Apex 1.3.0…");

    let (m, _) = run(&m, [UpdateEvent::Downloaded(Ok(PathBuf::from("C:\\t\\b.zip")))]);
    assert_eq!(m.state(), UpdateState::Ready);
    assert_eq!((m.chip_text(), m.title().as_str(), m.detail().as_str()), ("Update ready", "Apex 1.3.0 is ready", "You have 1.2.0."));
    assert_eq!(m.notes(), "• Faster");
    assert!(m.is_pending() && m.has_release_link() && m.has_actions() && !m.shows_check_now());
    // A check while it waits only shows it.
    let (again, fx) = run(&m, [UpdateEvent::Check { user_asked: true }]);
    assert_eq!((again.state(), fx.len()), (UpdateState::Ready, 0));

    let (m, _) = run(&m, [UpdateEvent::InstallOnClose(true)]);
    assert_eq!((m.state(), m.chip_text()), (UpdateState::InstallOnClose, "Updates on close"));
    assert_eq!(m.detail(), "It installs when you close Apex.");
    assert_eq!(m.menu_status(), "Apex 1.3.0 installs on close");
    let (back, _) = run(&m, [UpdateEvent::InstallOnClose(false)]);
    assert_eq!(back.state(), UpdateState::Ready);
    let (_, fx) = run(&m, [UpdateEvent::Exit]);
    assert_eq!(fx, vec![UpdateEffect::SwapOnExit(PathBuf::from("C:\\t\\b.zip"))]);
}

#[test]
fn install_now_installed_and_relaunch() {
    let (m, _) = run(&updater(), [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Ok(PathBuf::from("b.zip"))),
    ]);
    let (m, fx) = run(&m, [UpdateEvent::InstallNow]);
    assert!(m.is_installing() && !m.install_enabled());
    assert_eq!(fx, vec![UpdateEffect::Swap(PathBuf::from("b.zip"))]);
    let (twice, fx) = run(&m, [UpdateEvent::InstallNow]);
    assert!(fx.is_empty() && twice.is_installing());
    let (m, fx) = run(&m, [UpdateEvent::Swapped(None)]);
    assert_eq!((m.state(), fx), (UpdateState::Installed, vec![UpdateEffect::RequestRestart]));
    assert_eq!((m.chip_text(), m.title().as_str()), ("Restart to update", "Apex 1.3.0 is installed"));
    assert_eq!(m.detail(), "Restart Apex to start using it.");
    let (_, fx) = run(&m, [UpdateEvent::Exit]);
    assert_eq!(fx, vec![UpdateEffect::Relaunch]);
}

#[test]
fn install_and_download_failures() {
    let (ready, _) = run(&updater(), [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Ok(PathBuf::from("b.zip"))),
    ]);
    let (m, _) = run(&ready, [UpdateEvent::InstallNow, UpdateEvent::Swapped(Some("A file was in use or couldn't be replaced. Nothing was changed.".into()))]);
    assert_eq!(m.state(), UpdateState::InstallFailed);
    assert_eq!((m.chip_text(), m.title().as_str()), ("Update failed", "Couldn't install the update"));
    assert_eq!(m.detail(), "A file was in use or couldn't be replaced. Nothing was changed.");
    assert_eq!(m.menu_status(), "Couldn't install Apex 1.3.0");
    assert!(m.has_installer_link() && !m.can_retry());
    assert_eq!((m.installer_link_text(), m.installer_url()), ("Open the release page", Some("https://github.com/Blakintosh/apex/releases/tag/v1.3.0")));
    let (m, _) = run(&m, [UpdateEvent::Dismiss]);
    assert_eq!(m.state(), UpdateState::Idle);

    let (m, fx) = run(&updater(), [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Err(download_error("The download didn't match its checksum, so it wasn't kept."))),
    ]);
    assert_eq!(m.state(), UpdateState::DownloadFailed);
    assert_eq!(fx.last(), Some(&UpdateEffect::Log("Download failed: The download didn't match its checksum, so it wasn't kept.".into())));
    assert_eq!((m.title().as_str(), m.menu_status().as_str()), ("Couldn't download the update", "Couldn't download Apex 1.3.0"));
    assert!(m.can_retry());
    let (m, fx) = run(&m, [UpdateEvent::Retry]);
    assert_eq!((m.state(), fx), (UpdateState::Downloading, vec![UpdateEffect::Download(release("1.3.0"))]));
}

#[test]
fn blocked_copy_never_installs() {
    let blocked = AppUpdater::new("Apex", "1.2.0", Some("This copy isn't in a Black Ops III bin folder, so it can't update itself.".into()));
    let (m, _) = run(&blocked, [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Ok(PathBuf::from("b.zip"))),
    ]);
    assert!(m.is_install_blocked());
    let (m, fx) = run(&m, [UpdateEvent::InstallNow, UpdateEvent::InstallOnClose(true)]);
    assert_eq!((m.state(), fx.len()), (UpdateState::Ready, 0));
}

#[test]
fn stale_results_are_ignored() {
    let (m, fx) = run(&updater(), [UpdateEvent::Checked(Ok(release("9.0.0"))), UpdateEvent::Swapped(None), UpdateEvent::Retry]);
    assert_eq!((m.state(), fx.len()), (UpdateState::Idle, 0));
}

/// Ready for 1.3.0, the bundle on disk.
fn ready() -> AppUpdater {
    run(&updater(), [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Ok(PathBuf::from("b.zip"))),
    ])
    .0
}

#[test]
fn ap_upd_07_a_check_while_one_is_checking_or_downloading_starts_nothing() {
    let (checking, _) = run(&updater(), [UpdateEvent::Check { user_asked: false }]);
    let (again, fx) = run(&checking, [UpdateEvent::Check { user_asked: true }]);
    assert_eq!((again.state(), fx.len()), (UpdateState::Checking, 0));
    assert!(!again.check_now_enabled(), "Check now is off while it checks");
    assert_eq!(again.result_text(), "Checking for updates…");

    let downloading = run(&updater(), [UpdateEvent::Check { user_asked: false }, UpdateEvent::Checked(Ok(release("1.3.0")))]).0;
    assert_eq!(downloading.state(), UpdateState::Downloading);
    let (again, fx) = run(&downloading, [UpdateEvent::Check { user_asked: true }]);
    assert_eq!((again.state(), fx.len()), (UpdateState::Downloading, 0));
}

#[test]
fn ap_upd_09_the_menu_line_says_what_it_shows_and_why() {
    let (m, _) = run(&updater(), [UpdateEvent::Check { user_asked: true }, UpdateEvent::Checked(Err(UpdateError::new(CHECK_TITLE, "GitHub didn't answer in time.").brief("GitHub didn't answer")))]);
    assert!(m.menu_shows_warning() && !m.menu_shows_arrow());
    assert_eq!(m.menu_status_tip(), Some("GitHub didn't answer in time."), "the full reason is the tooltip");

    let downloading = run(&updater(), [UpdateEvent::Check { user_asked: false }, UpdateEvent::Checked(Ok(release("1.3.0")))]).0;
    assert!(downloading.menu_shows_arrow() && !downloading.menu_shows_warning());
    assert_eq!(downloading.menu_status_tip(), None);

    let up_to_date = run(&updater(), [UpdateEvent::Check { user_asked: true }, UpdateEvent::Checked(Ok(release("1.2.0")))]).0;
    assert!(!up_to_date.menu_shows_arrow() && !up_to_date.menu_shows_warning(), "up to date gets the check mark, not a glyph");

    let ready = ready();
    assert!(ready.menu_shows_arrow());
    let (installed, _) = run(&ready, [UpdateEvent::InstallNow, UpdateEvent::Swapped(None)]);
    assert!(installed.menu_shows_arrow());
    let (failed, _) = run(&ready, [UpdateEvent::InstallNow, UpdateEvent::Swapped(Some("x".into()))]);
    assert!(failed.menu_shows_warning() && failed.menu_status_tip().is_none());
}

#[test]
fn ap_upd_10_check_now_becomes_retry_after_a_failure_and_gives_way_to_the_status_line() {
    let (failed, _) = run(&updater(), [UpdateEvent::Check { user_asked: true }, UpdateEvent::Checked(Err(UpdateError::new(CHECK_TITLE, "x")))]);
    assert_eq!((failed.shows_check_now(), failed.check_now_text()), (true, "Retry"));
    assert_eq!(run(&failed, [UpdateEvent::Check { user_asked: true }]).0.check_now_text(), "Check now", "a new check says Checking, then the line");
    assert!(!ready().shows_check_now(), "while there is an update, the status line is the item");
}

#[test]
fn ap_upd_13_the_flyout_offers_the_actions_for_its_state() {
    let ready = ready();
    assert!(ready.has_actions() && ready.install_enabled() && ready.has_release_link());
    assert!(!ready.can_retry() && !ready.has_installer_link());

    let (on_close, _) = run(&ready, [UpdateEvent::InstallOnClose(true)]);
    assert!(on_close.has_actions() && on_close.install_enabled() && on_close.has_release_link());

    let (installed, _) = run(&ready, [UpdateEvent::InstallNow, UpdateEvent::Swapped(None)]);
    assert!(installed.has_actions() && !installed.has_release_link() && !installed.can_retry());

    let (install_failed, _) = run(&ready, [UpdateEvent::InstallNow, UpdateEvent::Swapped(Some("x".into()))]);
    assert!(install_failed.has_installer_link() && !install_failed.can_retry());

    let (download_failed, _) = run(&updater(), [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Err(download_error("x"))),
    ]);
    assert!(download_failed.can_retry() && download_failed.has_installer_link() && download_failed.has_actions());
    assert_eq!(download_failed.installer_link_text(), "Open the release page", "no installer asset, so the page");

    let (downloading, _) = run(&updater(), [UpdateEvent::Check { user_asked: false }, UpdateEvent::Checked(Ok(release("1.3.0")))]);
    assert!(!downloading.has_actions(), "no buttons while it downloads");
}

#[test]
fn ap_upd_13_a_blocked_copy_offers_no_install() {
    let blocked = AppUpdater::new("Apex", "1.2.0", Some("This copy isn't in a Black Ops III bin folder, so it can't update itself.".into()));
    let (m, _) = run(&blocked, [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Ok(PathBuf::from("b.zip"))),
    ]);
    assert!(m.is_install_blocked() && !m.install_enabled());
    assert_eq!(m.blocked_reason(), Some("This copy isn't in a Black Ops III bin folder, so it can't update itself."));
}

#[test]
fn ap_upd_18_dismiss_puts_a_failed_download_away() {
    let (failed, _) = run(&updater(), [
        UpdateEvent::Check { user_asked: false },
        UpdateEvent::Checked(Ok(release("1.3.0"))),
        UpdateEvent::Downloaded(Err(download_error("The download didn't match its checksum, so it wasn't kept."))),
    ]);
    assert_eq!(failed.state(), UpdateState::DownloadFailed);
    let (gone, fx) = run(&failed, [UpdateEvent::Dismiss]);
    assert_eq!((gone.state(), fx.len()), (UpdateState::Idle, 0));
    assert!(!gone.is_shown());
}

#[test]
fn ap_upd_18_a_waiting_update_stays_when_the_flyout_closes() {
    let ready = ready();
    let (still, _) = run(&ready, [UpdateEvent::Dismiss]);
    assert_eq!(still.state(), UpdateState::Ready);
    let (on_close, _) = run(&ready, [UpdateEvent::InstallOnClose(true), UpdateEvent::Dismiss]);
    assert_eq!(on_close.state(), UpdateState::InstallOnClose);
}
