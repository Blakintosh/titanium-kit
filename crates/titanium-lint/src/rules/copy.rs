//! TI-COPY-01 (sentence case) and TI-COPY-02 (ellipsis, exclamation, "Oops", vague verbs) on string literals passed
//! to Titanium's label APIs: associated functions of label types (`Button::new(id, "Save")`) and builder methods
//! that take text (`.tooltip("…")`). A literal that looks like an id (`"save-button"`) isn't copy and is skipped.

use syn::visit::Visit;

use super::{FileCtx, line_of};
use crate::finding::Finding;

/// Words that say nothing about what a button does.
const VAGUE_VERBS: &[&str] = &["OK", "Okay", "Yes", "No", "Submit", "Confirm", "Done"];

pub fn check(ctx: &FileCtx<'_>, out: &mut Vec<Finding>) {
    let mut visitor = CopyVisitor { ctx, out };
    visitor.visit_file(ctx.ast);
}

struct CopyVisitor<'a, 'b> {
    ctx: &'a FileCtx<'a>,
    out: &'b mut Vec<Finding>,
}

/// Where a literal was passed, for the messages.
struct Site {
    api: String,
    /// A button or verb, so the vague-verb check applies.
    action: bool,
}

impl<'ast> Visit<'ast> for CopyVisitor<'_, '_> {
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*node.func {
            let segments: Vec<String> = path.path.segments.iter().map(|s| s.ident.to_string()).collect();
            if let [.., ty, function] = segments.as_slice()
                && self.ctx.settings.label_types.contains(ty)
            {
                let action = matches!(ty.as_str(), "Button" | "Verb" | "SplitButton" | "HoldButton" | "ToolButton");
                let site = Site { api: format!("{ty}::{function}"), action };
                for arg in &node.args {
                    self.literal(arg, &site);
                }
            }
        }
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let method = node.method.to_string();
        if self.ctx.settings.label_methods.contains(&method) {
            let site = Site { api: format!(".{method}()"), action: matches!(method.as_str(), "confirm" | "secondary") };
            for arg in &node.args {
                self.literal(arg, &site);
            }
        }
        syn::visit::visit_expr_method_call(self, node);
    }
}

impl CopyVisitor<'_, '_> {
    fn literal(&mut self, expr: &syn::Expr, site: &Site) {
        let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(lit), .. }) = expr else { return };
        let text = lit.value();
        if !looks_like_copy(&text) {
            return;
        }
        let line = line_of(lit.span());
        let quoted = format!("\"{text}\"");
        if let Some(fixed) = sentence_case(&text, &self.ctx.settings.proper_nouns) {
            self.out.push(self.ctx.finding(
                line,
                "TI-COPY-01",
                format!("{quoted} in {} isn't sentence case", site.api),
                format!("write \"{fixed}\" (or add the proper noun to [lint] proper-nouns in titanium-lint.toml)"),
            ));
        }
        if text.contains("...") {
            let fixed = text.replace("...", "…");
            self.out.push(self.ctx.finding(line, "TI-COPY-02", format!("{quoted} in {} uses three dots", site.api), format!("use the ellipsis character: \"{fixed}\"")));
        }
        if text.trim_end().ends_with('!') {
            let fixed = text.trim_end().trim_end_matches('!');
            self.out.push(self.ctx.finding(line, "TI-COPY-02", format!("{quoted} in {} ends with \"!\"", site.api), format!("state it calmly: \"{fixed}\"")));
        }
        if words(&text).any(|w| w.eq_ignore_ascii_case("oops")) {
            self.out.push(self.ctx.finding(line, "TI-COPY-02", format!("{quoted} in {} says \"Oops\"", site.api), "say what happened and what to do next"));
        }
        if site.action && VAGUE_VERBS.iter().any(|v| v.eq_ignore_ascii_case(text.trim())) {
            self.out.push(self.ctx.finding(
                line,
                "TI-COPY-02",
                format!("{quoted} in {} doesn't say what the button does", site.api),
                "name the action: \"Delete map\", \"Build\", \"Keep changes\"",
            ));
        }
    }
}

/// Copy has a space or a capital; ids, keys and paths (`"save-button"`, `"build.log"`) don't.
fn looks_like_copy(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    let id_like = text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.:/#".contains(c));
    !id_like
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').filter(|w| !w.is_empty())
}

/// `None` when the text is sentence case; otherwise the text with the stray capitals lowered (and the first letter
/// raised). Proper nouns, acronyms (`GDT`), words with digits (`T7`) and quoted names keep their case. A new sentence
/// (after `.`, `?`, `!` or `:`) may start with a capital.
fn sentence_case(text: &str, proper_nouns: &[String]) -> Option<String> {
    let masked = mask_proper_nouns(text, proper_nouns);
    let mut fixed = String::with_capacity(text.len());
    let mut changed = false;
    // The first word must start with a capital; after `.`, `?`, `!` or `:` either case is fine.
    let mut first_word = true;
    let mut free = false;
    let mut in_quote = false;
    let mut word_start = true;
    let chars: Vec<(char, char)> = text.chars().zip(masked.chars()).collect();
    let mut index = 0;
    while index < chars.len() {
        let original = chars[index].0;
        if "\"“”`«»".contains(original) {
            in_quote = !in_quote;
        }
        if original.is_alphanumeric() && word_start {
            // The whole word, to judge it as one.
            let end = (index..chars.len()).find(|&i| !chars[i].0.is_alphanumeric() && chars[i].0 != '\'').unwrap_or(chars.len());
            let word: String = chars[index..end].iter().map(|c| c.0).collect();
            let is_masked = chars[index..end].iter().any(|c| c.1 == '\u{0}');
            let joined = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.0 == '+');
            let key = is_key_name(&word) || joined(index.checked_sub(1)) || joined(Some(end));
            let keep = is_masked || in_quote || key || is_acronym(&word) || word.chars().any(|c| c.is_ascii_digit());
            let first = word.chars().next().unwrap_or(' ');
            let out_word = if keep {
                word.clone()
            } else if first_word {
                if first.is_lowercase() && first.is_alphabetic() {
                    changed = true;
                    capitalise(&word)
                } else {
                    word.clone()
                }
            } else if free {
                word.clone()
            } else if first.is_uppercase() {
                changed = true;
                word.to_lowercase()
            } else {
                word.clone()
            };
            fixed.push_str(&out_word);
            first_word = false;
            free = false;
            word_start = false;
            index = end;
            continue;
        }
        fixed.push(original);
        word_start = !original.is_alphanumeric();
        if ".?!:".contains(original) {
            free = true;
        }
        index += 1;
    }
    changed.then_some(fixed)
}

/// Keys keep their capitals: "Save all (Ctrl+S)", "Close (Esc)".
fn is_key_name(word: &str) -> bool {
    const KEYS: &[&str] = &[
        "Ctrl", "Shift", "Alt", "Win", "Esc", "Enter", "Tab", "Space", "Backspace", "Delete", "Del", "Insert", "Home",
        "End", "PgUp", "PgDn", "Up", "Down", "Left", "Right",
    ];
    KEYS.contains(&word)
}

fn is_acronym(word: &str) -> bool {
    let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase())
        // Mixed-case product names like GSCode or iPhone count as written on purpose.
        || word.chars().skip(1).any(|c| c.is_uppercase()) && word.chars().any(|c| c.is_lowercase())
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The text with every proper noun's characters replaced by NUL (same length in chars), whole words only.
fn mask_proper_nouns(text: &str, proper_nouns: &[String]) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for noun in proper_nouns {
        let noun: Vec<char> = noun.chars().collect();
        if noun.is_empty() {
            continue;
        }
        let mut start = 0;
        while start + noun.len() <= chars.len() {
            let matches = chars[start..start + noun.len()] == noun[..];
            let before_ok = start == 0 || !chars[start - 1].is_alphanumeric();
            let after_ok = start + noun.len() == chars.len() || !chars[start + noun.len()].is_alphanumeric();
            if matches && before_ok && after_ok {
                for c in &mut chars[start..start + noun.len()] {
                    *c = '\u{0}';
                }
                start += noun.len();
            } else {
                start += 1;
            }
        }
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nouns() -> Vec<String> {
        vec!["Black Ops III".into(), "Workshop".into(), "VS Code".into()]
    }

    #[test]
    fn sentence_case_lowers_stray_capitals_only() {
        assert_eq!(sentence_case("Build Map", &nouns()).as_deref(), Some("Build map"));
        assert_eq!(sentence_case("Open in VS Code", &nouns()), None);
        assert_eq!(sentence_case("Publish to Workshop", &nouns()), None);
        assert_eq!(sentence_case("Launch Black Ops III", &nouns()), None);
        assert_eq!(sentence_case("Export GDT", &nouns()), None);
        assert_eq!(sentence_case("Saved. Reopen the map", &nouns()), None);
        assert_eq!(sentence_case("Open \"Mods Folder\"", &nouns()), None);
        assert_eq!(sentence_case("open the log", &nouns()).as_deref(), Some("Open the log"));
        assert_eq!(sentence_case("Couldn't build: the map is missing", &nouns()), None);
        assert_eq!(sentence_case("Save all (Ctrl+Shift+S)", &nouns()), None);
        assert_eq!(sentence_case("Zoom out (Ctrl + wheel)", &nouns()), None);
        assert_eq!(sentence_case("Close compare (Esc)", &nouns()), None);
        assert_eq!(sentence_case("Don't Save", &nouns()).as_deref(), Some("Don't save"));
    }

    #[test]
    fn ids_are_not_copy() {
        assert!(!looks_like_copy("save-button"));
        assert!(!looks_like_copy("build.log"));
        assert!(looks_like_copy("Save"));
        assert!(looks_like_copy("save the map"));
    }
}
