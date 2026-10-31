//! `titanium-lint.toml`: what an app tells the tool. It lives at the app's Cargo workspace root (beside the root
//! Cargo.toml), and finding it is how the tool finds the root.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::Deserialize;

pub const FILE_NAME: &str = "titanium-lint.toml";

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Config {
    /// Words the tier sources use in their reasons, such as `{io}` (the crate that does the app's IO). `{crate}` is
    /// always the crate a file is written for.
    #[serde(default)]
    pub vars: BTreeMap<String, String>,
    #[serde(default)]
    pub clippy: ClippyConfig,
    #[serde(default)]
    pub lint: LintConfig,
    /// Only the kit sets this: where its tokens, guide and DESIGN.md are, for `doc-check` and `design-md`.
    pub docs: Option<DocsConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct DocsConfig {
    /// `tokens.rs`, the truth for every scale.
    pub tokens: String,
    /// The guide whose Scales table must match it.
    pub guide: String,
    /// DESIGN.md, whose generated block `design-md` keeps.
    pub design: String,
    /// The component crate, read for its public components and enums.
    #[serde(rename = "crate")]
    pub krate: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ClippyConfig {
    /// One entry per clippy.toml to write.
    #[serde(default)]
    pub file: Vec<ClippyFile>,
    /// The app's own additions to a tier, by tier name. An entry whose path the tier already bans replaces its reason.
    #[serde(default)]
    pub tier: BTreeMap<String, TierSource>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ClippyFile {
    /// Relative to the workspace root.
    pub path: String,
    /// `app`, `core`, `platform`, `design-system` or `base`.
    pub tier: String,
    /// The crate the file is for. Defaults to the name of the folder the file is in.
    #[serde(rename = "crate")]
    pub krate: Option<String>,
}

/// A tier's source: the kit's `clippy/tiers/<tier>.toml`, or an app's `[clippy.tier.<tier>]` additions.
#[derive(Debug, Default, Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct TierSource {
    pub title: Option<String>,
    pub summary: Option<String>,
    /// Plain clippy settings (`too-many-lines-threshold = 100`), written in this order.
    #[serde(default)]
    pub settings: toml::Table,
    #[serde(default)]
    pub methods: Vec<Group>,
    #[serde(default)]
    pub types: Vec<Group>,
    #[serde(default)]
    pub macros: Vec<Group>,
    /// How to word the reason for each `Styled`/`StyledExt` method. The first rule that matches a method wins.
    #[serde(default)]
    pub styled: Vec<StyledRule>,
}

#[derive(Debug, Default, Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Group {
    /// Written as a comment above the group.
    pub note: Option<String>,
    #[serde(default)]
    pub ban: Vec<Ban>,
    /// Where the generated `Styled`/`StyledExt` entries go.
    #[serde(default)]
    pub styled: bool,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Ban {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct StyledRule {
    /// Exact method names.
    #[serde(default)]
    pub names: Vec<String>,
    /// A family matches its own name and every name that continues with `_`: `p` matches `p`, `p_4` and `p_neg_1`.
    /// `*` matches everything.
    #[serde(default)]
    pub families: Vec<String>,
    pub reason: String,
}

impl StyledRule {
    pub fn matches(&self, method: &str) -> bool {
        self.names.iter().any(|name| name == method)
            || self.families.iter().any(|family| {
                family == "*"
                    || method == family
                    || method.strip_prefix(family.as_str()).is_some_and(|rest| rest.starts_with('_'))
            })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct LintConfig {
    /// Words and phrases TI-COPY-01 lets keep their capitals (Black Ops III, Workshop, …), on top of the kit's own.
    #[serde(default)]
    pub proper_nouns: Vec<String>,
    /// More types whose associated functions take user-facing text (TI-COPY-01/02), on top of the kit's own.
    #[serde(default)]
    pub label_types: Vec<String>,
    /// More builder methods that take user-facing text, on top of the kit's own.
    #[serde(default)]
    pub label_methods: Vec<String>,
    /// Crates whose calls are IO when made from `render` (TI-REN-01), such as `bb_services`. Their `spawn*`
    /// functions are allowed.
    #[serde(default)]
    pub services: Vec<String>,
    /// Crates allowed to `#[allow(clippy::disallowed_*)]` (TI-ARCH-03). Defaults to titanium, chase and winx.
    pub escape_crates: Option<Vec<String>>,
    /// Single files outside those crates that may allow disallowed APIs, each with its reason: the one wrapper the
    /// rest of the app goes through (a guarded spawn, the clock). Build scripts never need listing.
    #[serde(default)]
    pub escape: Vec<EscapeFile>,
    /// Crates whose public components need the rustdoc sections and a story (TI-DOC-01). Defaults to titanium.
    pub doc_crates: Option<Vec<String>>,
    /// Paths (relative to the root, `/`-separated) the whole-workspace run skips.
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EscapeFile {
    /// Relative to the workspace root, `/`-separated.
    pub path: String,
    pub reason: String,
}

/// Checks what serde can't: every escape file has a reason and still exists.
pub fn validate(root: &Path, config: &Config) -> anyhow::Result<()> {
    for escape in &config.lint.escape {
        if escape.reason.trim().is_empty() {
            bail!("{FILE_NAME}: [[lint.escape]] {} needs a reason", escape.path);
        }
        if !root.join(&escape.path).is_file() {
            bail!("{FILE_NAME}: [[lint.escape]] {} doesn't exist; remove the entry", escape.path);
        }
    }
    Ok(())
}

/// Finds the workspace root: `--root`, else the nearest folder at or above the current one with a titanium-lint.toml.
pub fn find_root(explicit: Option<&Path>) -> anyhow::Result<PathBuf> {
    if let Some(root) = explicit {
        if !root.join(FILE_NAME).is_file() {
            bail!("{} has no {FILE_NAME}", root.display());
        }
        return Ok(root.to_path_buf());
    }
    let cwd = std::env::current_dir().context("reading the current folder")?;
    let mut dir = cwd.as_path();
    loop {
        if dir.join(FILE_NAME).is_file() {
            return Ok(dir.to_path_buf());
        }
        match dir.parent() {
            Some(parent) => dir = parent,
            None => bail!("no {FILE_NAME} in {} or above it; pass --root <workspace>", cwd.display()),
        }
    }
}

pub fn load(root: &Path) -> anyhow::Result<Config> {
    let path = root.join(FILE_NAME);
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}
