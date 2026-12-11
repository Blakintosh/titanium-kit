//! The syn rules: one file per family, each a function from a parsed file to findings.
//!
//! Every rule has a broken fixture (`fixtures/<ID>/bad.rs`) that must trip it and a fixed one (`good.rs`) that must
//! come back clean; `titanium-lint selftest` and `cargo test` check both, and `titanium-lint explain <ID>` prints them.
//!
//! A finding is silenced by `// allow(<ID>): <reason>` on its line or the comment lines above it. TI-ARCH-03 checks
//! that every such comment has a reason.

mod copy;
pub(crate) mod doc;
mod escape;
mod render;

use std::collections::{BTreeSet, HashSet};

use syn::visit_mut::VisitMut;

use crate::finding::Finding;

pub use doc::StoryIndex;

pub struct Rule {
    pub id: &'static str,
    pub title: &'static str,
    pub why: &'static str,
    pub bad: &'static str,
    /// How many findings of this rule the broken fixture must produce: no more, no fewer.
    pub hits: usize,
    pub good: &'static str,
}

macro_rules! fixture {
    ($id:literal, $file:literal) => {
        include_str!(concat!("../../fixtures/", $id, "/", $file))
    };
}

pub const RULES: &[Rule] = &[
    Rule {
        id: "TI-COPY-01",
        title: "Text passed to Titanium label APIs uses sentence case",
        why: "Labels, titles, hints and tooltips read as sentences: only the first word and proper nouns are capitalised.",
        bad: fixture!("TI-COPY-01", "bad.rs"),
        hits: 4,
        good: fixture!("TI-COPY-01", "good.rs"),
    },
    Rule {
        id: "TI-COPY-02",
        title: "No \"...\", no closing \"!\", no \"Oops\", no OK/Yes/No/Submit/Confirm/Done as button verbs",
        why: "Use the ellipsis character, stay calm, and name the action a button takes.",
        bad: fixture!("TI-COPY-02", "bad.rs"),
        hits: 4,
        good: fixture!("TI-COPY-02", "good.rs"),
    },
    Rule {
        id: "TI-REN-01",
        title: "No IO, locks or blocking inside fn render",
        why: "A frame has 16 ms. Locks, disk, processes and blocking waits belong on the entity or a background task.",
        bad: fixture!("TI-REN-01", "bad.rs"),
        hits: 3,
        good: fixture!("TI-REN-01", "good.rs"),
    },
    Rule {
        id: "TI-REN-02",
        title: "No cx.notify() or entity update inside fn render",
        why: "Notifying or updating from render schedules another render: a render loop.",
        bad: fixture!("TI-REN-02", "bad.rs"),
        hits: 2,
        good: fixture!("TI-REN-02", "good.rs"),
    },
    Rule {
        id: "TI-REN-03",
        title: "No sorting, collecting into a Vec, or format! in iterator closures inside fn render",
        why: "Per-frame allocation. Derive the data on the entity when it changes, and render what's there.",
        bad: fixture!("TI-REN-03", "bad.rs"),
        hits: 3,
        good: fixture!("TI-REN-03", "good.rs"),
    },
    Rule {
        id: "TI-ARCH-03",
        title: "Escape hatches carry a reason, and a stopgap says where it's tracked",
        why: "An #[allow] of a denied lint, or an allow(TI-…) comment, needs a reason. clippy::disallowed_* may only be \
              allowed in titanium, chase and winx. A reason that says \"stopgap\" names where the real fix is tracked.",
        bad: fixture!("TI-ARCH-03", "bad.rs"),
        hits: 4,
        good: fixture!("TI-ARCH-03", "good.rs"),
    },
    Rule {
        id: "TI-DOC-01",
        title: "Every public Titanium component has the rustdoc sections and a story",
        why: "Agents choose components from the docs: # Use when, # Don't use when and # Example, and stories() shows it.",
        bad: fixture!("TI-DOC-01", "bad.rs"),
        hits: 2,
        good: fixture!("TI-DOC-01", "good.rs"),
    },
];

pub fn rule(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.id.eq_ignore_ascii_case(id))
}

/// What the rules need to know beyond the file itself.
pub struct Settings {
    pub proper_nouns: Vec<String>,
    pub label_types: HashSet<String>,
    pub label_methods: HashSet<String>,
    pub services: HashSet<String>,
    pub escape_crates: HashSet<String>,
    /// Files (root-relative) that may allow disallowed APIs although their crate may not.
    pub escape_files: HashSet<String>,
    pub doc_crates: HashSet<String>,
    pub denied: BTreeSet<String>,
}

/// Proper nouns every app shares.
const KIT_PROPER_NOUNS: &[&str] = &["Titanium", "Windows", "GPUI", "Mica", "Segoe UI", "Public Sans", "Source Code Pro", "Treyarch"];

/// Types whose associated functions take user-facing text.
const KIT_LABEL_TYPES: &[&str] = &[
    "Badge", "Banner", "Button", "CheckRow", "Checkbox", "Chip", "ChipSearchField", "ChoiceOption", "CollapsedPane",
    "CollapsibleHeader", "ColorSwatch", "DialogSpec", "Dot", "DropOverlay", "DropZone", "EmptyState", "ErrorState",
    "Field", "FilterChip", "FlowList", "FlyoutButton", "FormSubheading", "Glyph", "HoldButton", "IconButton",
    "ImageTile", "LineItem", "LineSummary", "ListRow", "MenuBar", "MenuButton", "MenuEntry", "Message", "OverlayChip",
    "OverlayGroup", "OverlayText", "PaletteItem", "PickList", "ProgressLine", "PropertyRow", "RecordTable",
    "SectionHeading", "Segmented", "Slider", "SplitButton", "StatusBar", "StatusPill", "Tab", "TabStrip", "Thumbnail",
    "ToolButton", "ToolShell", "TreeGroup", "TreeNode", "UpdateChip", "Verb", "VirtualList",
];

/// Builder methods that take user-facing text.
const KIT_LABEL_METHODS: &[&str] = &[
    "label", "hint", "tooltip", "title", "subtitle", "placeholder", "message", "detail", "note", "empty", "tip",
    "right_tooltip", "accessible_name", "heading", "disabled", "confirm", "cancel", "secondary", "status", "tip_note",
];

impl Settings {
    pub fn new(config: &crate::config::LintConfig, denied: BTreeSet<String>) -> Self {
        let mut proper_nouns: Vec<String> = KIT_PROPER_NOUNS.iter().map(|s| s.to_string()).collect();
        proper_nouns.extend(config.proper_nouns.iter().cloned());
        // Longest first, so "Black Ops III" is masked before "Black".
        proper_nouns.sort_by_key(|noun| std::cmp::Reverse(noun.len()));
        let set = |kit: &[&str], app: &[String]| -> HashSet<String> {
            kit.iter().map(|s| s.to_string()).chain(app.iter().cloned()).collect()
        };
        let or_default = |configured: &Option<Vec<String>>, default: &[&str]| -> HashSet<String> {
            match configured {
                Some(list) => list.iter().cloned().collect(),
                None => default.iter().map(|s| s.to_string()).collect(),
            }
        };
        Self {
            proper_nouns,
            label_types: set(KIT_LABEL_TYPES, &config.label_types),
            label_methods: set(KIT_LABEL_METHODS, &config.label_methods),
            services: config.services.iter().cloned().collect(),
            escape_crates: or_default(&config.escape_crates, &["titanium", "chase", "winx"]),
            escape_files: config.escape.iter().map(|e| e.path.clone()).collect(),
            doc_crates: or_default(&config.doc_crates, &["titanium"]),
            denied,
        }
    }
}

/// One file, parsed, with what the rules need.
pub struct FileCtx<'a> {
    pub display: &'a str,
    pub krate: &'a str,
    pub source: &'a str,
    /// The file with `#[cfg(test)]` and `#[test]` items removed: the rules check shipped code.
    pub ast: &'a syn::File,
    pub settings: &'a Settings,
    /// The crate's stories, for TI-DOC-01 (only built for doc crates).
    pub stories: Option<&'a StoryIndex>,
}

impl FileCtx<'_> {
    pub fn finding(&self, line: usize, rule: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Finding {
        Finding { path: self.display.to_string(), line, rule, message: message.into(), fix: fix.into() }
    }
}

/// Parses and checks one file. A file that doesn't parse is reported, not skipped.
pub fn check_source(
    display: &str,
    krate: &str,
    source: &str,
    settings: &Settings,
    stories: Option<&StoryIndex>,
) -> Vec<Finding> {
    let mut ast = match syn::parse_file(source) {
        Ok(ast) => ast,
        Err(error) => {
            let line = error.span().start().line;
            return vec![Finding {
                path: display.to_string(),
                line,
                rule: "PARSE",
                message: format!("doesn't parse: {error}"),
                fix: "fix the syntax error; the rules can't check this file".into(),
            }];
        }
    };
    StripTests.visit_file_mut(&mut ast);
    let ctx = FileCtx { display, krate, source, ast: &ast, settings, stories };
    let mut findings = Vec::new();
    copy::check(&ctx, &mut findings);
    render::check(&ctx, &mut findings);
    escape::check(&ctx, &mut findings);
    if settings.doc_crates.contains(krate) {
        doc::check(&ctx, &mut findings);
    }
    let allows = suppressions(source);
    findings.retain(|f| f.rule == "TI-ARCH-03" || !allows.silences(f.rule, f.line));
    findings.sort();
    findings.dedup();
    findings
}

/// `// allow(TI-…): reason` comments, by line.
pub struct Suppressions {
    /// (line, rule, has a reason)
    pub entries: Vec<(usize, String, bool)>,
    /// Lines that are only a comment, so an allow can sit several comment lines above its finding.
    comment_lines: HashSet<usize>,
}

impl Suppressions {
    fn silences(&self, rule: &str, line: usize) -> bool {
        self.entries.iter().any(|(at, id, reason)| {
            *reason && id.eq_ignore_ascii_case(rule) && (*at == line || (*at < line && (*at + 1..line).all(|l| self.comment_lines.contains(&l))))
        })
    }
}

pub fn suppressions(source: &str) -> Suppressions {
    let mut entries = Vec::new();
    let mut comment_lines = HashSet::new();
    for (index, line) in source.lines().enumerate() {
        let number = index + 1;
        if line.trim_start().starts_with("//") {
            comment_lines.insert(number);
        }
        let mut rest = line;
        while let Some(at) = rest.find("allow(TI-") {
            let after = &rest[at + "allow(".len()..];
            let Some(close) = after.find(')') else { break };
            let id = after[..close].trim().to_string();
            let tail = after[close + 1..].trim_start();
            let reason = tail.strip_prefix(':').map(str::trim).is_some_and(|r| !r.is_empty());
            // Only comments count: the text must follow `//` on that line.
            if line[..line.len() - rest.len() + at].contains("//") {
                entries.push((number, id, reason));
            }
            rest = &after[close..];
        }
    }
    Suppressions { entries, comment_lines }
}

/// Removes `#[cfg(test)]` modules and `#[test]` functions.
struct StripTests;

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg") && attr.meta.require_list().is_ok_and(|l| l.tokens.to_string() == "test"))
    })
}

impl VisitMut for StripTests {
    fn visit_file_mut(&mut self, file: &mut syn::File) {
        file.items.retain(|item| !item_is_test(item));
        syn::visit_mut::visit_file_mut(self, file);
    }

    fn visit_item_mod_mut(&mut self, module: &mut syn::ItemMod) {
        if let Some((_, items)) = &mut module.content {
            items.retain(|item| !item_is_test(item));
        }
        syn::visit_mut::visit_item_mod_mut(self, module);
    }
}

fn item_is_test(item: &syn::Item) -> bool {
    match item {
        syn::Item::Mod(m) => is_test(&m.attrs),
        syn::Item::Fn(f) => is_test(&f.attrs),
        syn::Item::Impl(i) => is_test(&i.attrs),
        syn::Item::Use(u) => is_test(&u.attrs),
        _ => false,
    }
}

/// The source line a span starts on.
pub fn line_of(span: proc_macro2::Span) -> usize {
    span.start().line
}

/// The fixture's crate, from its `//! crate: <name>` header (default: an app crate).
pub fn fixture_crate(source: &str) -> &str {
    source
        .lines()
        .find_map(|line| line.trim().strip_prefix("//! crate:"))
        .map(str::trim)
        .unwrap_or("app")
}

/// Settings for fixtures: the kit defaults plus one proper noun and one services crate, and the kit's denied lints.
pub fn fixture_settings() -> Settings {
    let config = crate::config::LintConfig {
        proper_nouns: vec!["Black Ops III".into(), "Workshop".into()],
        services: vec!["app_services".into()],
        ..Default::default()
    };
    let denied = ["clippy::unwrap_used", "clippy::panic", "clippy::disallowed_methods", "clippy::disallowed_types", "unsafe_code"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    Settings::new(&config, denied)
}

/// Runs one fixture on its own, as the selftest and `explain` do.
pub fn check_fixture(name: &str, source: &str) -> Vec<Finding> {
    let settings = fixture_settings();
    let krate = fixture_crate(source);
    let stories = settings.doc_crates.contains(krate).then(|| StoryIndex::from_sources([source]));
    check_source(name, krate, source, &settings, stories.as_ref())
}

/// Every rule's bad fixture trips it, and every good fixture is clean. Returns the problems.
pub fn selftest() -> Vec<String> {
    let mut problems = Vec::new();
    for rule in RULES {
        let bad = check_fixture(&format!("fixtures/{}/bad.rs", rule.id), rule.bad);
        let hits = bad.iter().filter(|f| f.rule == rule.id).count();
        if hits == 0 {
            problems.push(format!("{}: the broken fixture didn't trip the rule", rule.id));
        } else if hits != rule.hits {
            problems.push(format!(
                "{}: the broken fixture should trip the rule {} times and trips it {hits}; a rule that gained or lost a case \
                 changes `hits` together with its fixture",
                rule.id, rule.hits
            ));
        }
        let good = check_fixture(&format!("fixtures/{}/good.rs", rule.id), rule.good);
        for finding in good {
            problems.push(format!("{}: the fixed fixture isn't clean: {}", rule.id, finding.text()));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_trips_its_fixture_and_passes_the_fix() {
        let problems = selftest();
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn an_allow_comment_silences_only_its_rule_and_needs_a_reason() {
        let source = "fn f() {\n    // allow(TI-REN-01): measured, 0.1 ms\n    x();\n    // allow(TI-REN-02)\n    y();\n}\n";
        let s = suppressions(source);
        assert!(s.silences("TI-REN-01", 3));
        assert!(!s.silences("TI-REN-02", 5), "no reason, no silence");
        assert!(!s.silences("TI-REN-03", 3));
    }
}
