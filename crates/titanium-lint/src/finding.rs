//! A finding, and the two ways it prints: `path:line RULE-ID message → fix` for people and agents, JSON for tools.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    /// Relative to the workspace root, `/`-separated.
    pub path: String,
    pub line: usize,
    pub rule: &'static str,
    pub message: String,
    pub fix: String,
}

impl Finding {
    pub fn text(&self) -> String {
        format!("{}:{} {} {} → {}", self.path, self.line, self.rule, self.message, self.fix)
    }
}

pub fn json(findings: &[Finding], files: usize) -> String {
    let report = serde_json::json!({ "version": 1, "files": files, "findings": findings });
    serde_json::to_string_pretty(&report).unwrap_or_default()
}
