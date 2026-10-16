//! A GitHub release as the updater reads it, why a check can fail, and when the automatic checks run.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::config::UpdateConfig;
use crate::text::{NotesStyle, compare_versions, notes_preview};

/// The automatic check runs at most this often.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

pub(crate) const CHECK_TITLE: &str = "Couldn't check for updates";
pub(crate) const DOWNLOAD_TITLE: &str = "Couldn't download the update";

/// Whether the automatic check is due: never checked, a day or more since, or the clock went back.
pub fn is_check_due(last_check: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    match last_check {
        None => true,
        Some(last) => now < last || (now - last).to_std().is_ok_and(|since| since >= CHECK_INTERVAL),
    }
}

/// The new `LastUpdateCheckUtc` to save before checking, or None when no check is due.
pub fn check_to_record(last_check: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    is_check_due(last_check, now).then_some(now)
}

/// Whether What's new opens by itself: a version that hasn't been shown yet, and not a build with no version. (The
/// app also requires an install, which is its own to know.)
pub fn whats_new_due(running_version: &str, last_seen: Option<&str>) -> bool {
    !running_version.starts_with("0.0.0") && last_seen != Some(running_version)
}

/// A release newer than (or as new as) the running app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page_url: String,
    pub notes_preview: Option<String>,
    pub bundle_name: String,
    /// Empty when the release isn't newer and has no bundle.
    pub bundle_url: String,
    pub bundle_size: u64,
    pub digest: Option<String>,
    pub installer_url: Option<String>,
}

/// Why a check, download or install didn't work, as the control and the log say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateError {
    pub title: String,
    pub message: String,
    /// The reason in a few words, for "Couldn't check · <brief>".
    pub brief: String,
    /// What lay underneath, for the log only.
    pub cause: Option<String>,
}

impl UpdateError {
    pub fn new(title: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { title: title.into(), brief: message.clone(), message, cause: None }
    }

    #[must_use]
    pub fn brief(mut self, brief: impl Into<String>) -> Self {
        self.brief = brief.into();
        self
    }

    #[must_use]
    pub fn cause(mut self, cause: impl std::fmt::Display) -> Self {
        self.cause = Some(cause.to_string());
        self
    }

    /// The log's tail: the message, then the cause in brackets.
    pub fn log_text(&self) -> String {
        match &self.cause {
            Some(cause) => format!("{} ({cause})", self.message),
            None => self.message.clone(),
        }
    }
}

fn text(element: &Value, name: &str) -> Option<String> {
    element.get(name).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

/// Reads GitHub's release JSON (`Release.Parse`): the tag, the page, the bundle asset and its digest, the installer
/// asset. A newer release without its bundle is an error; an older one doesn't need one.
pub fn parse_release(json: &str, config: &UpdateConfig) -> Result<Release, UpdateError> {
    let unreadable = || {
        UpdateError::new(CHECK_TITLE, "GitHub's answer couldn't be read.").brief("GitHub's answer couldn't be read")
    };
    let root: Value = serde_json::from_str(json).map_err(|e| unreadable().cause(e))?;
    let tag = root.get("tag_name").and_then(Value::as_str).ok_or_else(unreadable)?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    let page = text(&root, "html_url").unwrap_or_else(|| config.releases_page());
    let bundle_name = config.bundle_name(&version);
    let setup_name = config.installer_name();
    let mut bundle = None;
    let mut installer = None;
    if let Some(Value::Array(assets)) = root.get("assets") {
        for asset in assets {
            let name = text(asset, "name").unwrap_or_default();
            if name.eq_ignore_ascii_case(&bundle_name) {
                bundle = Some(asset);
            } else if name.eq_ignore_ascii_case(&setup_name) {
                installer = text(asset, "browser_download_url");
            }
        }
    }

    let Some((asset, url)) = bundle.and_then(|b| text(b, "browser_download_url").map(|u| (b, u))) else {
        if compare_versions(&version, &config.current_version).is_le() {
            return Ok(Release {
                version,
                page_url: page,
                notes_preview: None,
                bundle_name,
                bundle_url: String::new(),
                bundle_size: 0,
                digest: None,
                installer_url: installer,
            });
        }
        return Err(UpdateError::new(CHECK_TITLE, format!("Release {version} has no {bundle_name} to install."))
            .brief(format!("release {version} has nothing to install")));
    };
    let digest = text(asset, "digest").and_then(|d| {
        let prefix = d.get(..7)?;
        prefix.eq_ignore_ascii_case("sha256:").then(|| d[7..].trim().to_lowercase())
    });
    let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
    let notes = text(&root, "body");
    Ok(Release {
        version,
        page_url: page,
        notes_preview: notes_preview(notes.as_deref(), NotesStyle::App),
        bundle_name,
        bundle_url: url,
        bundle_size: size,
        digest,
        installer_url: installer,
    })
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    pub(crate) fn config(current: &str) -> UpdateConfig {
        let mut c = UpdateConfig::new("apex", "Apex", "Blakintosh/apex", current, "bin/Apex.exe");
        c.feed_override = None;
        c
    }

    #[test]
    fn once_a_day() {
        let now = Utc.with_ymd_and_hms(2026, 10, 16, 12, 0, 0).single().unwrap();
        let hours = |h: i64| now - chrono::Duration::hours(h);
        assert!(is_check_due(None, now));
        assert!(!is_check_due(Some(hours(23)), now));
        assert!(is_check_due(Some(hours(24)), now));
        assert!(is_check_due(Some(now + chrono::Duration::hours(1)), now), "a clock that went back checks");
        assert_eq!(check_to_record(Some(hours(25)), now), Some(now));
        assert_eq!(check_to_record(None, now), Some(now));
        assert_eq!(check_to_record(Some(hours(1)), now), None);
    }

    #[test]
    fn whats_new_opens_once_per_version() {
        assert!(whats_new_due("1.2.0", None));
        assert!(whats_new_due("1.2.0", Some("1.1.0")));
        assert!(!whats_new_due("1.2.0", Some("1.2.0")));
        assert!(!whats_new_due("0.0.0", None));
        assert!(!whats_new_due("0.0.0+abc", Some("1.0.0")));
    }

    #[test]
    fn parses_the_release() {
        let digest = "ab".repeat(32);
        let json = format!(
            r###"{{"tag_name":"v1.3.0","html_url":"https://github.com/Blakintosh/apex/releases/tag/v1.3.0",
            "body":"## What's new\n- Faster","assets":[
            {{"name":"apex-setup.exe","browser_download_url":"https://x/setup.exe"}},
            {{"name":"Apex-1.3.0-win-x64.zip","browser_download_url":"https://x/b.zip","size":1234,"digest":"SHA256:{}"}}]}}"###,
            digest.to_uppercase()
        );
        let release = parse_release(&json, &config("1.2.0")).unwrap();
        assert_eq!(release.version, "1.3.0");
        assert_eq!(release.bundle_url, "https://x/b.zip");
        assert_eq!(release.bundle_size, 1234);
        assert_eq!(release.digest.as_deref(), Some(digest.as_str()));
        assert_eq!(release.installer_url.as_deref(), Some("https://x/setup.exe"));
        assert_eq!(release.notes_preview.as_deref(), Some("What's new\n• Faster"));
    }

    #[test]
    fn missing_bundle_only_matters_when_newer() {
        let json = r#"{"tag_name":"1.2.0","assets":[]}"#;
        let same = parse_release(json, &config("1.2.0")).unwrap();
        assert_eq!(same.page_url, "https://github.com/Blakintosh/apex/releases/latest");
        let err = parse_release(json, &config("1.1.0")).unwrap_err();
        assert_eq!(err.message, "Release 1.2.0 has no apex-1.2.0-win-x64.zip to install.");
        assert_eq!(err.brief, "release 1.2.0 has nothing to install");
        let bad = parse_release("{}", &config("1.0.0")).unwrap_err();
        assert_eq!((bad.message.as_str(), bad.brief.as_str()), ("GitHub's answer couldn't be read.", "GitHub's answer couldn't be read"));
    }

    #[test]
    fn asset_names_follow_the_config() {
        let json = r#"{"tag_name":"v2.0.0","assets":[
            {"name":"App_2.0.0.zip","browser_download_url":"https://x/a.zip","digest":"sha256:ff"},
            {"name":"App-Installer.exe","browser_download_url":"https://x/i.exe"}]}"#;
        let c = config("1.0.0").with_assets("App_{version}.zip", "App-Installer.exe");
        let release = parse_release(json, &c).unwrap();
        assert_eq!((release.bundle_url.as_str(), release.installer_url.as_deref()), ("https://x/a.zip", Some("https://x/i.exe")));
    }

    #[test]
    fn feed_override() {
        let mut c = config("1.0.0");
        assert_eq!(c.feed_url(), "https://api.github.com/repos/Blakintosh/apex/releases/latest");
        c.feed_override = Some("file:///C:/feed.json".into());
        assert_eq!(c.feed_url(), "file:///C:/feed.json");
    }
}
