//! TI-ARCH-03: escape hatches stay visible.
//!
//! - `#[allow(..)]` / `#[expect(..)]` of a lint the workspace denies needs a reason: `reason = "…"` in the attribute,
//!   or a `// allow: …` comment on its line or the line above.
//! - `clippy::disallowed_*` may only be allowed in the escape crates (titanium, chase, winx), in build scripts, and in
//!   the files titanium-lint.toml lists under `[[lint.escape]]` with a reason. Elsewhere the missing API belongs in
//!   the kit.
//! - A reason that says "stopgap" names where the real fix is tracked: an issue (`#12`, `owner/repo#12`), a URL, a
//!   doc (`docs/rust/remaining.md`), or "tracked in …".
//! - `// allow(TI-…)` comments need a reason after a colon, and name a rule that exists.

use syn::punctuated::Punctuated;
use syn::visit::Visit;

use super::{FileCtx, RULES, line_of, suppressions};
use crate::finding::Finding;

pub fn check(ctx: &FileCtx<'_>, out: &mut Vec<Finding>) {
    let lines: Vec<&str> = ctx.source.lines().collect();
    let mut visitor = AttrVisitor { ctx, lines: &lines, out };
    // Inner attributes of the file (`#![allow(..)]`) aren't visited as items.
    for attr in &ctx.ast.attrs {
        visitor.attribute(attr);
    }
    visitor.visit_file(ctx.ast);

    for (line, id, has_reason) in suppressions(ctx.source).entries {
        if RULES.iter().all(|rule| !rule.id.eq_ignore_ascii_case(&id)) {
            out.push(ctx.finding(line, "TI-ARCH-03", format!("`allow({id})` names no titanium-lint rule"), "use a rule ID from `titanium-lint rules`"));
        } else if !has_reason {
            out.push(ctx.finding(line, "TI-ARCH-03", format!("`allow({id})` has no reason"), format!("write `// allow({id}): <why this case is fine>`")));
        } else if let Some(text) = lines.get(line - 1) {
            check_stopgap(ctx, line, text, out);
        }
    }
}

struct AttrVisitor<'a, 'b> {
    ctx: &'a FileCtx<'a>,
    lines: &'a [&'a str],
    out: &'b mut Vec<Finding>,
}

impl<'ast> Visit<'ast> for AttrVisitor<'_, '_> {
    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        self.attribute(node);
    }

    fn visit_file(&mut self, node: &'ast syn::File) {
        // The file's own inner attributes were checked in `check`; visit the items only.
        for item in &node.items {
            self.visit_item(item);
        }
    }
}

impl AttrVisitor<'_, '_> {
    fn attribute(&mut self, attr: &syn::Attribute) {
        let kind = if attr.path().is_ident("allow") {
            "allow"
        } else if attr.path().is_ident("expect") {
            "expect"
        } else {
            return;
        };
        let Ok(metas) = attr.parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated) else { return };
        let mut lints = Vec::new();
        let mut reason = None;
        for meta in metas {
            match meta {
                syn::Meta::Path(path) => {
                    lints.push(path.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::"));
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("reason") => {
                    if let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) = &nv.value {
                        reason = Some(s.value());
                    }
                }
                _ => {}
            }
        }
        let start = line_of(attr.pound_token.span);
        let end = attr.bracket_token.span.close().start().line;
        let comment = self.allow_comment(start, end);
        let reason = reason.or(comment);
        let denied: Vec<&String> = lints
            .iter()
            .filter(|lint| self.ctx.settings.denied.contains(*lint) || lint.starts_with("clippy::disallowed_"))
            .collect();
        if denied.is_empty() {
            return;
        }
        let names = denied.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
        let escape = denied.iter().any(|lint| lint.starts_with("clippy::disallowed_"));
        let may_escape = self.ctx.settings.escape_crates.contains(self.ctx.krate)
            || self.ctx.settings.escape_files.contains(self.ctx.display)
            || is_build_script(self.ctx.display);
        if escape && !may_escape {
            let mut allowed: Vec<&str> = self.ctx.settings.escape_crates.iter().map(String::as_str).collect();
            allowed.sort_unstable();
            self.out.push(self.ctx.finding(
                start,
                "TI-ARCH-03",
                format!("`#[{kind}({names})]` in {}: only {} may allow disallowed APIs", self.ctx.krate, allowed.join(", ")),
                "add what's missing to Titanium (or winx) and call that instead; if this file is the app's one wrapper                  around the API, list it under [[lint.escape]] in titanium-lint.toml with its reason",
            ));
        }
        match reason.as_deref().map(str::trim) {
            None | Some("") => self.out.push(self.ctx.finding(
                start,
                "TI-ARCH-03",
                format!("`#[{kind}({names})]` has no reason"),
                format!("write `#[{kind}({names}, reason = \"<why>\")]` or a `// allow: <why>` comment above it"),
            )),
            Some(text) => check_stopgap(self.ctx, start, text, self.out),
        }
    }

    /// A `// allow: …` comment on the attribute's lines, or in the comments and attributes stacked right above it
    /// (a reason may run over several comment lines).
    fn allow_comment(&self, start: usize, end: usize) -> Option<String> {
        let block_above = (1..start).rev().take_while(|&line| {
            self.lines.get(line - 1).is_some_and(|text| {
                let text = text.trim_start();
                text.starts_with("//") || text.starts_with("#[") || text.starts_with("#![")
            })
        });
        (start..=end).chain(block_above).find_map(|line| {
            let text = self.lines.get(line - 1)?;
            let at = text.find("// allow:")?;
            Some(text[at + "// allow:".len()..].trim().to_string())
        })
    }
}

/// A crate's `build.rs`: it runs at build time, not in the app, so the app tier's bans don't describe it.
fn is_build_script(display: &str) -> bool {
    display == "build.rs" || (display.ends_with("/build.rs") && !display.contains("/src/"))
}

fn check_stopgap(ctx: &FileCtx<'_>, line: usize, reason: &str, out: &mut Vec<Finding>) {
    let lower = reason.to_lowercase();
    if !lower.contains("stopgap") {
        return;
    }
    if !has_tracking_note(&lower) {
        out.push(ctx.finding(
            line,
            "TI-ARCH-03",
            "a stopgap without a tracking note".to_string(),
            "say where the real fix is tracked: \"stopgap (tracked in docs/rust/remaining.md#kit): …\", an issue (#12) or a URL",
        ));
    }
}

fn has_tracking_note(reason: &str) -> bool {
    let issue = reason.match_indices('#').any(|(at, _)| reason[at + 1..].starts_with(|c: char| c.is_ascii_digit()));
    issue
        || reason.contains("http://")
        || reason.contains("https://")
        || reason.contains(".md")
        || reason.contains("tracked in ")
        || reason.contains("tracked at ")
        || reason.contains("tracking: ")
}

#[cfg(test)]
mod tests {
    use super::has_tracking_note;
    use crate::rules::{check_source, fixture_settings};

    const WRAPPER: &str = "// allow: the one place plain background spawning is wrapped.
#[allow(clippy::disallowed_methods)]
fn spawn() {}
";

    #[test]
    fn build_scripts_and_listed_files_may_escape() {
        let mut settings = fixture_settings();
        let in_app = check_source("crates/app/src/guard.rs", "app", WRAPPER, &settings, None);
        assert_eq!(in_app.len(), 1, "an unlisted app file may not escape");
        assert!(check_source("crates/app/build.rs", "app", WRAPPER, &settings, None).is_empty());
        settings.escape_files.insert("crates/app/src/guard.rs".into());
        assert!(check_source("crates/app/src/guard.rs", "app", WRAPPER, &settings, None).is_empty());
    }

    #[test]
    fn tracking_notes() {
        assert!(has_tracking_note("stopgap (tracked in docs/rust/remaining.md): the kit has no redo"));
        assert!(has_tracking_note("stopgap until blakintosh/titanium-kit#14"));
        assert!(has_tracking_note("stopgap, see https://github.com/x/y/issues/3"));
        assert!(!has_tracking_note("stopgap: this moves into the kit"));
    }
}
