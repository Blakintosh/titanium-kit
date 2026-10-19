//! Which files to lint and which crate each belongs to, read from the workspace's Cargo.toml files.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Context;

pub struct SourceFile {
    pub path: PathBuf,
    /// Relative to the root, `/`-separated.
    pub display: String,
    /// The package the file belongs to (its Cargo name), and its folder.
    pub krate: String,
    pub crate_dir: PathBuf,
}

pub struct Workspace {
    pub root: PathBuf,
    /// The member crates' folders and names.
    pub members: Vec<(PathBuf, String)>,
    /// Lints the workspace denies or forbids, as written in an `allow`: `clippy::unwrap_used`, `unsafe_code`.
    pub denied: BTreeSet<String>,
}

impl Workspace {
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        let manifest = read_toml(&root.join("Cargo.toml"))?;
        let workspace = &manifest["workspace"];
        let mut members = Vec::new();
        for member in workspace["members"].as_array().into_iter().flatten().filter_map(|m| m.as_str()) {
            for dir in expand_member(root, member) {
                if let Some(name) = package_name(&dir) {
                    members.push((dir, name));
                }
            }
        }
        let mut denied = BTreeSet::new();
        for (tool, prefix) in [("rust", ""), ("clippy", "clippy::")] {
            let Some(table) = workspace["lints"][tool].as_table() else { continue };
            for (name, level) in table {
                let level = level.as_str().or_else(|| level.get("level").and_then(|l| l.as_str()));
                if matches!(level, Some("deny" | "forbid")) {
                    denied.insert(format!("{prefix}{name}"));
                }
            }
        }
        Ok(Self { root: root.to_path_buf(), members, denied })
    }

    /// Every `.rs` file under each member's `src/`, plus its `build.rs`, minus the excluded paths.
    pub fn all_files(&self, exclude: &[String]) -> Vec<SourceFile> {
        let mut files = Vec::new();
        for (dir, name) in &self.members {
            let mut paths = Vec::new();
            walk(&dir.join("src"), &mut paths);
            let build = dir.join("build.rs");
            if build.is_file() {
                paths.push(build);
            }
            for path in paths {
                let display = self.display(&path);
                if exclude.iter().any(|e| display.starts_with(e.trim_end_matches('/'))) || is_test_module(&path) {
                    continue;
                }
                files.push(SourceFile { path, display, krate: name.clone(), crate_dir: dir.clone() });
            }
        }
        files.sort_by(|a, b| a.display.cmp(&b.display));
        files
    }

    /// The files named on the command line: `.rs` files, or folders to walk. A file's crate is the nearest package
    /// above it.
    pub fn named_files(&self, names: &[PathBuf]) -> anyhow::Result<Vec<SourceFile>> {
        let cwd = std::env::current_dir().context("reading the current folder")?;
        let mut files = Vec::new();
        for name in names {
            let path = if name.is_absolute() { name.clone() } else { cwd.join(name) };
            let mut paths = Vec::new();
            if path.is_dir() {
                walk(&path, &mut paths);
            } else if path.extension().is_some_and(|e| e == "rs") {
                paths.push(path);
            }
            for path in paths.into_iter().filter(|p| !is_test_module(p)) {
                let (crate_dir, krate) = owning_package(&path).unwrap_or_default();
                files.push(SourceFile { display: self.display(&path), path, krate, crate_dir });
            }
        }
        Ok(files)
    }

    pub fn display(&self, path: &Path) -> String {
        if let Ok(rest) = path.strip_prefix(&self.root) {
            return rest.to_string_lossy().replace('\\', "/");
        }
        let clean = |p: &Path| dunce(p).to_string_lossy().replace('\\', "/");
        let (path, root) = (clean(path), clean(&self.root));
        match path.strip_prefix(&root) {
            Some(rest) => rest.trim_start_matches('/').to_string(),
            None => path,
        }
    }
}

/// Paths without Windows' `\\?\` prefix, so canonical and plain paths compare.
fn dunce(path: &Path) -> PathBuf {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let text = canonical.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
}

fn read_toml(path: &Path) -> anyhow::Result<toml::Value> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

fn package_name(dir: &Path) -> Option<String> {
    let manifest = read_toml(&dir.join("Cargo.toml")).ok()?;
    manifest["package"]["name"].as_str().map(str::to_string)
}

fn owning_package(path: &Path) -> Option<(PathBuf, String)> {
    path.ancestors().skip(1).find_map(|dir| package_name(dir).map(|name| (dir.to_path_buf(), name)))
}

/// A file its parent module declares under `#[cfg(test)]` (`#[cfg(test)] mod boot_tests;`): test code, which the
/// rules skip as they skip `#[cfg(test)]` items inside a file.
pub fn is_test_module(path: &Path) -> bool {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else { return false };
    let at_crate_root = dir.file_name().is_some_and(|n| n == "src") && matches!(stem, "lib" | "main");
    if at_crate_root || stem == "build" {
        return false;
    }
    let (name, parents): (&str, Vec<PathBuf>) = if stem == "mod" {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else { return false };
        let Some(up) = dir.parent() else { return false };
        (name, vec![up.join(format!("{name}.rs")), up.join("mod.rs"), up.join("lib.rs"), up.join("main.rs")])
    } else {
        let mut parents = vec![dir.join("mod.rs"), dir.join("lib.rs"), dir.join("main.rs")];
        if let (Some(up), Some(dir_name)) = (dir.parent(), dir.file_name().and_then(|n| n.to_str())) {
            parents.push(up.join(format!("{dir_name}.rs")));
        }
        (stem, parents)
    };
    parents.iter().filter(|p| p.as_path() != path).any(|parent| {
        std::fs::read_to_string(parent).is_ok_and(|text| declares_test_module(&text, name))
    })
}

fn declares_test_module(text: &str, name: &str) -> bool {
    let mut under_cfg_test = false;
    for line in text.lines().map(str::trim) {
        if line == "#[cfg(test)]" {
            under_cfg_test = true;
        } else if line.starts_with("#[") || line.is_empty() || line.starts_with("//") {
            // Other attributes and comments can sit between the cfg and the mod.
        } else {
            let declared = line
                .trim_start_matches("pub(crate) ")
                .trim_start_matches("pub(super) ")
                .trim_start_matches("pub ")
                .strip_prefix("mod ")
                .and_then(|rest| rest.strip_suffix(';'))
                .is_some_and(|m| m.trim() == name);
            if under_cfg_test && declared {
                return true;
            }
            under_cfg_test = false;
        }
    }
    false
}

/// Every `.rs` file under a crate's `src/`.
pub fn crate_sources(crate_dir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    walk(&crate_dir.join("src"), &mut paths);
    paths
}

/// `crates/*` style members: a trailing `*` means every folder there with a Cargo.toml.
fn expand_member(root: &Path, member: &str) -> Vec<PathBuf> {
    match member.strip_suffix("/*") {
        Some(parent) => {
            let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join(parent))
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.join("Cargo.toml").is_file())
                .collect();
            dirs.sort();
            dirs
        }
        None => vec![root.join(member)],
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                walk(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::declares_test_module;

    #[test]
    fn finds_cfg_test_module_declarations() {
        assert!(declares_test_module("mod a;\n#[cfg(test)]\nmod boot_tests;\n", "boot_tests"));
        assert!(declares_test_module("#[cfg(test)]\n#[path = \"x.rs\"]\npub(crate) mod io_tests;\n", "io_tests"));
        assert!(!declares_test_module("#[cfg(test)]\nuse x;\nmod boot_tests;\n", "boot_tests"));
        assert!(!declares_test_module("mod boot_tests;\n", "boot_tests"));
    }
}
