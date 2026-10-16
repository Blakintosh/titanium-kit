//! What the updater needs to know about the app it updates. Everything app-specific is here; the rest of the crate
//! names no app.

use std::path::{Path, PathBuf};

use crate::feed::FEED_VARIABLE;

/// Set on the relaunched app to the pid of the version that started it, so it waits for that one to exit.
pub const PARENT_VARIABLE: &str = "GSCODE_UPDATE_PARENT";

/// The app's identity and where it runs. Build one with [`UpdateConfig::new`] and the `with_*` methods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateConfig {
    /// The release id, `blackbird` or `apex`. Names the download folder and, by default, the release assets and the
    /// user agent.
    pub product_id: String,
    /// What the app calls itself in texts and the log (`Apex`).
    pub display_name: String,
    /// `owner/repo` on GitHub.
    pub repository: String,
    pub current_version: String,
    /// The bundle path of the app's own exe (`bin/Apex.exe`); it installs under the running exe's name. Its first
    /// folder (`bin`) is the folder the running exe must sit in, and the Black Ops III folder is as many folders
    /// above the exe as this path is deep.
    pub exe_bundle_path: String,
    /// Every bundle path this app installs, the exe included. Other existing files are never replaced.
    pub bundle_files: Vec<String>,
    /// The running exe.
    pub exe_path: PathBuf,
    /// `updates.log`: failures go here (a failed automatic check shows nothing on screen).
    pub log_file: Option<PathBuf>,
    /// `GSCODE_UPDATE_FEED` when set: read instead of GitHub's latest release.
    pub feed_override: Option<String>,
    /// A test feed for the release notes (a URL or a local file) read instead of GitHub's release for a tag;
    /// `{version}` in it is replaced by the version asked for.
    pub notes_feed_override: Option<String>,
    /// Where bundles are downloaded: `%TEMP%\gscode-updates\<id>`.
    pub download_folder: PathBuf,
    /// The bundle's asset name; `{id}` and `{version}` are replaced. `{id}-{version}-win-x64.zip` by default.
    pub bundle_asset: String,
    /// The installer's asset name, offered when an install fails; `{id}` is replaced. `{id}-setup.exe` by default.
    pub installer_asset: String,
    /// The HTTP User-Agent. `<id>/<version>` by default.
    pub user_agent: String,
}

impl UpdateConfig {
    /// A config with the defaults: the exe is the only bundle file, the running exe is this process's, the test feed
    /// comes from `GSCODE_UPDATE_FEED`, downloads go to `%TEMP%\gscode-updates\<id>`, there is no log file.
    pub fn new(product_id: &str, display_name: &str, repository: &str, current_version: &str, exe_bundle_path: &str) -> Self {
        Self {
            product_id: product_id.into(),
            display_name: display_name.into(),
            repository: repository.into(),
            current_version: current_version.into(),
            exe_bundle_path: exe_bundle_path.into(),
            bundle_files: vec![exe_bundle_path.into()],
            exe_path: std::env::current_exe().unwrap_or_default(),
            log_file: None,
            feed_override: std::env::var(FEED_VARIABLE).ok().filter(|v| !v.is_empty()),
            notes_feed_override: None,
            download_folder: std::env::temp_dir().join("gscode-updates").join(product_id),
            bundle_asset: "{id}-{version}-win-x64.zip".into(),
            installer_asset: "{id}-setup.exe".into(),
            user_agent: format!("{product_id}/{current_version}"),
        }
    }

    /// Every bundle path the app installs (the exe included).
    #[must_use]
    pub fn with_bundle_files(mut self, files: &[&str]) -> Self {
        self.bundle_files = files.iter().map(|f| (*f).to_string()).collect();
        self
    }

    /// Writes `updates.log` in `folder`.
    #[must_use]
    pub fn with_log_folder(mut self, folder: &Path) -> Self {
        self.log_file = Some(folder.join("updates.log"));
        self
    }

    #[must_use]
    pub fn with_exe_path(mut self, exe: &Path) -> Self {
        self.exe_path = exe.to_path_buf();
        self
    }

    #[must_use]
    pub fn with_download_folder(mut self, folder: &Path) -> Self {
        self.download_folder = folder.to_path_buf();
        self
    }

    #[must_use]
    pub fn with_assets(mut self, bundle: &str, installer: &str) -> Self {
        self.bundle_asset = bundle.into();
        self.installer_asset = installer.into();
        self
    }

    #[must_use]
    pub fn with_user_agent(mut self, user_agent: &str) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// The release feed: the override, or GitHub's latest release of the repository.
    pub fn feed_url(&self) -> String {
        match &self.feed_override {
            Some(feed) => feed.clone(),
            None => format!("https://api.github.com/repos/{}/releases/latest", self.repository),
        }
    }

    /// Where `version`'s release notes are read: the override, or GitHub's release for the tag `v<version>`.
    pub fn notes_url(&self, version: &str) -> String {
        match &self.notes_feed_override {
            Some(feed) => feed.replace("{version}", version),
            None => format!("https://api.github.com/repos/{}/releases/tags/v{version}", self.repository),
        }
    }

    /// The bundle asset's name for `version`.
    pub fn bundle_name(&self, version: &str) -> String {
        self.bundle_asset.replace("{id}", &self.product_id).replace("{version}", version)
    }

    /// The installer asset's name.
    pub fn installer_name(&self) -> String {
        self.installer_asset.replace("{id}", &self.product_id)
    }

    /// The release page when the feed doesn't give one.
    pub fn releases_page(&self) -> String {
        format!("https://github.com/{}/releases/latest", self.repository)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_names() {
        let mut c = UpdateConfig::new("apex", "Apex", "Blakintosh/apex", "1.0.0", "bin/Apex.exe");
        c.feed_override = None;
        assert_eq!(c.bundle_files, ["bin/Apex.exe"]);
        assert_eq!(c.user_agent, "apex/1.0.0");
        assert_eq!(c.bundle_name("1.2.3"), "apex-1.2.3-win-x64.zip");
        assert_eq!(c.installer_name(), "apex-setup.exe");
        assert_eq!(c.feed_url(), "https://api.github.com/repos/Blakintosh/apex/releases/latest");
        assert_eq!(c.notes_url("1.2.3"), "https://api.github.com/repos/Blakintosh/apex/releases/tags/v1.2.3");
        assert!(c.download_folder.ends_with(Path::new("gscode-updates").join("apex")));
        assert_eq!(c.releases_page(), "https://github.com/Blakintosh/apex/releases/latest");
    }

    #[test]
    fn overrides() {
        let mut c = UpdateConfig::new("x", "X", "o/r", "1.0.0", "bin/x.exe")
            .with_bundle_files(&["bin/x.exe", "bin/y.dll"])
            .with_assets("{id}_{version}.zip", "{id}-installer.exe")
            .with_user_agent("agent");
        c.feed_override = Some("file:///C:/feed.json".into());
        c.notes_feed_override = Some("file:///C:/notes-{version}.json".into());
        assert_eq!(c.feed_url(), "file:///C:/feed.json");
        assert_eq!(c.notes_url("2.0.0"), "file:///C:/notes-2.0.0.json");
        assert_eq!((c.bundle_name("2.0.0").as_str(), c.installer_name().as_str()), ("x_2.0.0.zip", "x-installer.exe"));
        assert_eq!((c.bundle_files.len(), c.user_agent.as_str()), (2, "agent"));
    }
}
