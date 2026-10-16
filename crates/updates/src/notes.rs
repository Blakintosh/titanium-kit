//! What's new: the running version's notes, read from its GitHub release so the release stays the one place they are
//! written (nothing is bundled to drift from it). Blocking; run it off the UI thread.

use std::time::Duration;

use serde_json::Value;

use crate::config::UpdateConfig;
use crate::feed::{self, FetchError};
use crate::markdown::{Block, parse_blocks};

/// How long reading the notes may take.
pub const NOTES_TIMEOUT: Duration = Duration::from_secs(15);

/// One release's notes as GitHub publishes them: the Markdown body and the release's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseNotes {
    pub version: String,
    pub body: String,
    pub url: String,
}

impl ReleaseNotes {
    /// The notes as blocks to draw, without the notes' own "<App> <version>" title.
    pub fn blocks(&self, config: &UpdateConfig) -> Vec<Block> {
        parse_blocks(&self.body, Some(&format!("{} {}", config.display_name, self.version)))
    }

    /// Whether the release page may be opened: only https links.
    pub fn has_https_url(&self) -> bool {
        self.url.starts_with("https://")
    }
}

/// Notes for a version (no leading `v`), or why they couldn't be read, in a sentence for the panel.
pub fn fetch_notes(config: &UpdateConfig, version: &str) -> Result<ReleaseNotes, String> {
    let json = feed::read_feed(&config.notes_url(version), &config.user_agent, NOTES_TIMEOUT).map_err(|e| notes_error(&e, version))?;
    // A body that isn't JSON reads as a failed connection, as it did in the C#.
    let root: Value = serde_json::from_str(&json).map_err(|_| unreachable_text())?;
    let string = |name: &str| root.get(name).and_then(Value::as_str).unwrap_or("").to_string();
    let body = string("body");
    if body.trim().is_empty() {
        return Err(format!("The release for {version} has no notes."));
    }
    Ok(ReleaseNotes { version: version.into(), body, url: string("html_url") })
}

/// The sentence for a feed failure.
fn notes_error(error: &FetchError, version: &str) -> String {
    match error {
        FetchError::Status(404) => format!("There are no published notes for {version} yet."),
        FetchError::Status(403 | 429) => "GitHub is limiting requests. Try again in a while.".into(),
        FetchError::Status(code) => format!("GitHub answered {code}. Try again in a while."),
        FetchError::Timeout => "GitHub didn't answer in time.".into(),
        FetchError::BadUrl | FetchError::Io(_) => unreachable_text(),
    }
}

fn unreachable_text() -> String {
    "GitHub couldn't be reached. Check your connection.".into()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::markdown::BlockKind;

    fn config(feed: &Path) -> UpdateConfig {
        let mut c = UpdateConfig::new("apex", "Apex", "Blakintosh/apex", "1.3.0", "bin/Apex.exe");
        let url = format!("file:///{}", feed.display().to_string().replace('\\', "/"));
        c.notes_feed_override = Some(url.replace("notes.json", "notes-{version}.json"));
        c
    }

    fn write(dir: &Path, version: &str, json: &str) {
        std::fs::write(dir.join(format!("notes-{version}.json")), json).unwrap();
    }

    #[test]
    fn reads_notes_from_a_file_feed() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "1.3.0", r##"{"body":"# Apex 1.3.0\n- Faster","html_url":"https://github.com/x/y/releases/tag/v1.3.0"}"##);
        let c = config(&dir.path().join("notes.json"));
        let notes = fetch_notes(&c, "1.3.0").unwrap();
        assert!(notes.has_https_url());
        let blocks = notes.blocks(&c);
        assert_eq!(blocks.len(), 1);
        assert_eq!((blocks[0].kind, blocks[0].text.as_str()), (BlockKind::Bullet, "Faster"));
    }

    #[test]
    fn says_why_notes_cant_be_read() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "1.0.0", r#"{"body":"  ","html_url":"https://x"}"#);
        write(dir.path(), "1.1.0", "not json");
        let c = config(&dir.path().join("notes.json"));
        assert_eq!(fetch_notes(&c, "1.0.0").unwrap_err(), "The release for 1.0.0 has no notes.");
        assert_eq!(fetch_notes(&c, "1.1.0").unwrap_err(), "GitHub couldn't be reached. Check your connection.");
        assert_eq!(fetch_notes(&c, "9.9.9").unwrap_err(), "GitHub couldn't be reached. Check your connection.");
        let mut bad = c.clone();
        bad.notes_feed_override = Some("ftp://nope".into());
        assert_eq!(fetch_notes(&bad, "1.0.0").unwrap_err(), "GitHub couldn't be reached. Check your connection.");
    }

    #[test]
    fn feed_failures_have_their_sentences() {
        let say = |e: FetchError| notes_error(&e, "1.3.0");
        assert_eq!(say(FetchError::Status(404)), "There are no published notes for 1.3.0 yet.");
        assert_eq!(say(FetchError::Status(403)), "GitHub is limiting requests. Try again in a while.");
        assert_eq!(say(FetchError::Status(429)), "GitHub is limiting requests. Try again in a while.");
        assert_eq!(say(FetchError::Status(502)), "GitHub answered 502. Try again in a while.");
        assert_eq!(say(FetchError::Timeout), "GitHub didn't answer in time.");
        assert_eq!(say(FetchError::Io("x".into())), "GitHub couldn't be reached. Check your connection.");
    }

    #[test]
    fn only_https_links_open() {
        let notes = ReleaseNotes { version: "1".into(), body: "x".into(), url: "http://x".into() };
        assert!(!notes.has_https_url());
        assert!(!ReleaseNotes { url: String::new(), ..notes }.has_https_url());
    }
}
