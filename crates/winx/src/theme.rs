//! One per-user theme choice for the desktop tools. Only an explicit user action writes it.
//! The watcher observes the directory because replacing a file changes its identity.
use std::io;
use std::path::PathBuf;

use notify::{RecursiveMode, Watcher as _};

const FILE: &str = "theme.txt";

#[derive(Clone)]
pub struct Preference(PathBuf);

impl Preference {
    /// Isolated installs keep their own settings. Integration tests can opt into a shared scratch directory.
    pub fn for_user(isolated: bool) -> Option<Self> {
        let variable = |key| std::env::var_os(key).filter(|s| !s.is_empty()).map(PathBuf::from);
        if let Some(dir) = variable("TITANIUM_THEME_DIR") {
            return Some(Self(dir));
        }
        if isolated {
            return None;
        }
        let folder = if cfg!(debug_assertions) { "Titanium-dev" } else { "Titanium" };
        Some(Self(variable("APPDATA")?.join(folder)))
    }

    pub fn read(&self) -> Option<String> {
        let value = std::fs::read_to_string(self.0.join(FILE)).ok()?;
        Some(value.trim().to_owned())
    }

    /// Rename in the same directory so that other windows never see a partially written choice.
    pub fn save(&self, name: &str) -> io::Result<()> {
        std::fs::create_dir_all(&self.0)?;
        let staging = self.0.join(format!("theme-{}.tmp", std::process::id()));
        std::fs::write(&staging, name)?;
        std::fs::rename(&staging, self.0.join(FILE)).inspect_err(|_| {
            let _ = std::fs::remove_file(&staging);
        })
    }

    /// Coalesce duplicate notifications. Observe before the initial read to cover a simultaneous selection.
    pub fn watch(&self) -> notify::Result<Changes> {
        std::fs::create_dir_all(&self.0)?;
        let path = self.0.join(FILE);
        let (tx, rx) = async_channel::bounded(1);
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(event) = event
                && !event.kind.is_access()
                && event.paths.contains(&path)
            {
                let _ = tx.try_send(());
            }
        })?;
        watcher.watch(&self.0, RecursiveMode::NonRecursive)?;
        Ok(Changes { _watcher: watcher, rx })
    }
}

pub struct Changes {
    _watcher: notify::RecommendedWatcher,
    rx: async_channel::Receiver<()>,
}

impl Changes {
    pub async fn changed(&self) -> bool {
        self.rx.recv().await.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_reader_sees_replacements() {
        let dir = std::env::temp_dir().join(format!("titanium-theme-{}", std::process::id()));
        let a = Preference(dir.clone());
        let b = Preference(dir.clone());
        a.save("TreyarchLight").unwrap();
        assert_eq!(b.read().as_deref(), Some("TreyarchLight"));
        b.save("System").unwrap();
        assert_eq!(a.read().as_deref(), Some("System"));
        std::fs::remove_file(dir.join(FILE)).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
