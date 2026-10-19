//! TI-ARCH-03: escape hatches stay visible.
//!
//! - `#[allow(..)]` / `#[expect(..)]` of a lint the workspace denies needs a reason: `reason = "…"` in the attribute,
//!   or a `// allow: …` comment on its line or the line above.
//! - `clippy::disallowed_*` may only be allowed in the escape crates (titanium, chase, winx): elsewhere the missing
//!   API belongs in the kit.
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
        if escape && !self.ctx.settings.escape_crates.contains(self.ctx.krate) {
            let mut allowed: Vec<&str> = self.ctx.settings.escape_crates.iter().map(String::as_str).collect();
            allowed.sort_unstable();
            self.out.push(self.ctx.finding(
                start,
                "TI-ARCH-03",
                format!("`#[{kind}({names})]` in {}: only {} may allow disallowed APIs", self.ctx.krate, allowed.join(", ")),
                "add what's missing to Titanium (or winx) and call that instead",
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

    /// A `// allow: …` comment on the attribute's lines or the line just above.
    fn allow_comment(&self, start: usize, end: usize) -> Option<String> {
        let above = start.checked_sub(1).filter(|l| *l >= 1);
        above.into_iter().chain(start..=end).find_map(|line| {
            let text = self.lines.get(line - 1)?;
            let at = text.find("// allow:")?;
            Some(text[at + "// allow:".len()..].trim().to_string())
        })
    }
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

    #[test]
    fn tracking_notes() {
        assert!(has_tracking_note("stopgap (tracked in docs/rust/remaining.md): the kit has no redo"));
        assert!(has_tracking_note("stopgap until blakintosh/titanium-kit#14"));
        assert!(has_tracking_note("stopgap, see https://github.com/x/y/issues/3"));
        assert!(!has_tracking_note("stopgap: this moves into the kit"));
    }
}
