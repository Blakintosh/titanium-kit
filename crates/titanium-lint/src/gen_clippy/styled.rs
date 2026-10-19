//! Every `gpui::Styled` and `gpui_base::StyledExt` method of the pinned GPUI, read from its sources.
//!
//! Clippy's `disallowed-methods` takes no globs, so the app tier lists each method. Most `Styled` methods are written
//! by gpui-pre-macros (`styles.rs`): tables of prefixes (`p`, `mt`, `rounded_tl`) and suffixes (`4`, `1_2`, `md`)
//! that the macros multiply out. This file reads those tables and repeats the multiplication. Anything it doesn't
//! recognise is an error, not a skip: a silently shorter list would let methods through after a GPUI bump.

use std::collections::{BTreeMap, HashSet};

use anyhow::{Context, anyhow, bail};
use proc_macro2::{TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::visit::Visit;

/// One trait's methods, in source order.
pub struct TraitMethods {
    /// The clippy path of the trait, such as `gpui::Styled`.
    pub path: &'static str,
    pub methods: Vec<String>,
}

#[derive(Clone)]
struct TableEntry {
    key: String,
    auto_allowed: bool,
}

/// The tables and entry points of gpui-pre-macros' `styles.rs`.
struct Generator {
    tables: BTreeMap<String, Vec<TableEntry>>,
    fns: BTreeMap<String, syn::ItemFn>,
}

/// `Styled` from gpui-pre's `styled.rs`, expanding its macro calls with gpui-pre-macros' `styles.rs`.
pub fn styled(styled_rs: &str, styles_rs: &str) -> anyhow::Result<TraitMethods> {
    let generator = Generator::parse(styles_rs)?;
    let file = syn::parse_file(styled_rs).context("parsing gpui-pre's styled.rs")?;
    let item = find_trait(&file, "Styled").ok_or_else(|| anyhow!("gpui-pre's styled.rs has no `trait Styled`"))?;
    let mut methods = Vec::new();
    for member in &item.items {
        match member {
            syn::TraitItem::Fn(f) => methods.push(f.sig.ident.to_string()),
            syn::TraitItem::Macro(m) => {
                let name = last_segment(&m.mac.path);
                methods.extend(generator.expand(&name)?);
            }
            _ => {}
        }
    }
    Ok(TraitMethods { path: "gpui::Styled", methods: dedup(methods) })
}

/// `StyledExt` from gpui-base's `styled.rs`. Its macros are local `macro_rules!` that write `fn $name`.
pub fn styled_ext(source: &str) -> anyhow::Result<TraitMethods> {
    let file = syn::parse_file(source).context("parsing gpui-base's styled.rs")?;
    let local_macros: HashSet<String> = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Macro(m) if m.mac.path.is_ident("macro_rules") => {
                let ident = m.ident.as_ref()?;
                m.mac.tokens.to_string().contains("fn $").then(|| ident.to_string())
            }
            _ => None,
        })
        .collect();
    let item =
        find_trait(&file, "StyledExt").ok_or_else(|| anyhow!("gpui-base's styled.rs has no `trait StyledExt`"))?;
    let mut methods = Vec::new();
    for member in &item.items {
        match member {
            syn::TraitItem::Fn(f) => methods.push(f.sig.ident.to_string()),
            syn::TraitItem::Macro(m) => {
                let name = last_segment(&m.mac.path);
                if !local_macros.contains(&name) {
                    bail!("StyledExt calls `{name}!`, which gen-clippy doesn't know how to expand");
                }
                let first = m.mac.tokens.clone().into_iter().find_map(|t| match t {
                    TokenTree::Ident(ident) => Some(ident.to_string()),
                    _ => None,
                });
                methods.push(first.ok_or_else(|| anyhow!("`{name}!` in StyledExt names no method"))?);
            }
            _ => {}
        }
    }
    Ok(TraitMethods { path: "gpui_base::StyledExt", methods: dedup(methods) })
}

fn find_trait<'a>(file: &'a syn::File, name: &str) -> Option<&'a syn::ItemTrait> {
    file.items.iter().find_map(|item| match item {
        syn::Item::Trait(t) if t.ident == name => Some(t),
        _ => None,
    })
}

fn last_segment(path: &syn::Path) -> String {
    path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default()
}

fn dedup(names: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    names.into_iter().filter(|name| seen.insert(name.clone())).collect()
}

impl Generator {
    fn parse(source: &str) -> anyhow::Result<Self> {
        // The multiplication below copies two choices of the macros. Check they are still made the same way.
        for fingerprint in [
            r#"format_ident!("{name}{negation_qualifier}")"#,
            r#"format_ident!("{name}{negation_qualifier}_{length}")"#,
            r#"("_neg", quote! { - })"#,
            r#"box_style_suffix.suffix != "auto" || box_style_prefix.auto_allowed"#,
        ] {
            if !squash(source).contains(&squash(fingerprint)) {
                bail!(
                    "gpui-pre-macros' styles.rs no longer contains `{fingerprint}`: its method names may be built \
                     differently now. Update crates/titanium-lint/src/gen_clippy/styled.rs"
                );
            }
        }
        let file = syn::parse_file(source).context("parsing gpui-pre-macros' styles.rs")?;
        let mut tables = BTreeMap::new();
        let mut fns = BTreeMap::new();
        for item in file.items {
            let syn::Item::Fn(f) = item else { continue };
            if let Some(table) = table_of(&f) {
                tables.insert(f.sig.ident.to_string(), table);
            }
            fns.insert(f.sig.ident.to_string(), f);
        }
        Ok(Self { tables, fns })
    }

    /// The methods one entry-point macro writes.
    fn expand(&self, macro_name: &str) -> anyhow::Result<Vec<String>> {
        let f = self
            .fns
            .get(macro_name)
            .ok_or_else(|| anyhow!("Styled calls `{macro_name}!`, which styles.rs doesn't define"))?;
        let mut walker = Walker { generator: self, loops: Vec::new(), out: Vec::new(), error: None };
        walker.visit_block(&f.block);
        if let Some(error) = walker.error {
            return Err(error.context(format!("expanding `{macro_name}!`")));
        }
        Ok(walker.out)
    }

    fn table(&self, name: &str) -> anyhow::Result<&[TableEntry]> {
        self.tables.get(name).map(Vec::as_slice).ok_or_else(|| anyhow!("styles.rs has no table `{name}()`"))
    }
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// A table function's entries: `fn margin_box_style_prefixes() -> Vec<..> { vec![ BoxStylePrefix { prefix: "m", .. } ] }`.
fn table_of(f: &syn::ItemFn) -> Option<Vec<TableEntry>> {
    let syn::Stmt::Expr(syn::Expr::Macro(m), _) = f.block.stmts.last()? else { return None };
    if !m.mac.path.is_ident("vec") {
        return None;
    }
    let exprs = m.mac.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated).ok()?;
    let mut entries = Vec::new();
    for expr in exprs {
        let syn::Expr::Struct(s) = expr else { return None };
        let mut key = None;
        let mut auto_allowed = true;
        for field in &s.fields {
            let syn::Member::Named(name) = &field.member else { continue };
            match (name.to_string().as_str(), &field.expr) {
                ("prefix" | "suffix", syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. })) => {
                    key = Some(s.value());
                }
                ("auto_allowed", syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Bool(b), .. })) => {
                    auto_allowed = b.value;
                }
                _ => {}
            }
        }
        entries.push(TableEntry { key: key?, auto_allowed });
    }
    Some(entries)
}

/// Walks one macro's body: literal `fn name` inside `quote!`, `for prefix in table()` loops around the setters, and
/// calls to the shared generators.
struct Walker<'g> {
    generator: &'g Generator,
    /// The tables of the enclosing `for` loops, outermost first.
    loops: Vec<Vec<TableEntry>>,
    out: Vec<String>,
    error: Option<anyhow::Error>,
}

impl Walker<'_> {
    fn fail(&mut self, error: anyhow::Error) {
        self.error.get_or_insert(error);
    }

    fn table_call(&self, expr: &syn::Expr) -> Option<String> {
        let syn::Expr::Call(call) = expr else { return None };
        let syn::Expr::Path(path) = &*call.func else { return None };
        let name = last_segment(&path.path);
        self.generator.tables.contains_key(&name).then_some(name)
    }

    fn box_methods(&mut self, prefixes: &[TableEntry], suffixes: &[TableEntry]) {
        for prefix in prefixes {
            self.out.push(prefix.key.clone());
            for suffix in suffixes {
                if suffix.key != "auto" || prefix.auto_allowed {
                    self.out.push(join(&prefix.key, "", &suffix.key));
                }
                if suffix.key != "auto" {
                    self.out.push(join(&prefix.key, "_neg", &suffix.key));
                }
            }
        }
    }
}

fn join(name: &str, negation: &str, length: &str) -> String {
    if length.is_empty() { format!("{name}{negation}") } else { format!("{name}{negation}_{length}") }
}

impl<'ast> Visit<'ast> for Walker<'_> {
    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        match self.table_call(&node.expr) {
            Some(name) => match self.generator.table(&name) {
                Ok(table) => {
                    self.loops.push(table.to_vec());
                    self.visit_block(&node.body);
                    self.loops.pop();
                }
                Err(error) => self.fail(error),
            },
            None => syn::visit::visit_expr_for_loop(self, node),
        }
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        let syn::Expr::Path(path) = &*node.func else {
            return syn::visit::visit_expr_call(self, node);
        };
        let name = last_segment(&path.path);
        match name.as_str() {
            "generate_custom_value_setter" => match self.loops.as_slice() {
                [prefixes] => {
                    let names: Vec<String> = prefixes.iter().map(|p| p.key.clone()).collect();
                    self.out.extend(names);
                }
                _ => self.fail(anyhow!("generate_custom_value_setter outside a single prefix loop")),
            },
            "generate_predefined_setter" => {
                let negate = matches!(
                    node.args.iter().nth(5),
                    Some(syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Bool(b), .. })) if b.value
                );
                match self.loops.as_slice() {
                    [prefixes, suffixes] => {
                        let negation = if negate { "_neg" } else { "" };
                        let names: Vec<String> = prefixes
                            .iter()
                            .flat_map(|p| suffixes.iter().map(move |s| join(&p.key, negation, &s.key)))
                            .collect();
                        self.out.extend(names);
                    }
                    _ => self.fail(anyhow!("generate_predefined_setter outside a prefix and a suffix loop")),
                }
            }
            "generate_box_style_methods" => {
                let tables: Vec<Option<String>> = node.args.iter().take(2).map(|a| self.table_call(a)).collect();
                match tables.as_slice() {
                    [Some(prefixes), Some(suffixes)] => {
                        match (self.generator.table(prefixes), self.generator.table(suffixes)) {
                            (Ok(p), Ok(s)) => {
                                let (p, s) = (p.to_vec(), s.to_vec());
                                self.box_methods(&p, &s);
                            }
                            (Err(e), _) | (_, Err(e)) => self.fail(e),
                        }
                    }
                    _ => self.fail(anyhow!("generate_box_style_methods called without two table calls")),
                }
            }
            other if other.starts_with("generate_") => match self.generator.fns.get(other) {
                // A helper that only gathers the others (`generate_methods`): walk into it.
                Some(f) if f.sig.inputs.is_empty() => {
                    let block = f.block.clone();
                    self.visit_block(&block);
                }
                _ => self.fail(anyhow!("styles.rs calls `{other}`, which gen-clippy doesn't know how to expand")),
            },
            _ => syn::visit::visit_expr_call(self, node),
        }
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if node.path.is_ident("quote") {
            literal_fns(node.tokens.clone(), &mut self.out);
        }
    }
}

/// `fn name` pairs anywhere in a token stream (`#name` interpolations are skipped: those are the generated ones).
fn literal_fns(tokens: TokenStream, out: &mut Vec<String>) {
    let mut after_fn = false;
    for token in tokens {
        match token {
            TokenTree::Ident(ident) if after_fn => {
                out.push(ident.to_string());
                after_fn = false;
            }
            TokenTree::Ident(ident) => after_fn = ident == "fn",
            TokenTree::Group(group) => {
                literal_fns(group.stream(), out);
                after_fn = false;
            }
            TokenTree::Punct(_) | TokenTree::Literal(_) => after_fn = false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: &str = include_str!("../../fixtures/gen-clippy/styles.rs");
    const STYLED: &str = include_str!("../../fixtures/gen-clippy/styled.rs");
    const STYLED_EXT: &str = include_str!("../../fixtures/gen-clippy/styled_ext.rs");

    #[test]
    fn multiplies_the_tables_out_like_the_macros() {
        let styled = styled(STYLED, STYLES).unwrap();
        assert_eq!(
            styled.methods,
            [
                "style", // hand-written
                "w", "w_0", "w_neg_0", "w_auto", "w_full", "w_neg_full", // box: auto allowed
                "gap", "gap_0", "gap_neg_0", "gap_full", "gap_neg_full", // box: no auto
                "rounded", "rounded_md", // corners: no negation
                "visible", "invisible", // literal fns in quote!
                "p", "p_0", "p_neg_0", "p_full", "p_neg_full", // padding macro
                "border", "border_1", "border_color", // border loop, then its literal fn
                "bg", // hand-written
            ]
        );
    }

    #[test]
    fn reads_styled_ext_and_its_local_macros() {
        let ext = styled_ext(STYLED_EXT).unwrap();
        assert_eq!(ext.methods, ["h_flex", "font_bold"]);
    }

    #[test]
    fn an_unknown_generator_is_an_error() {
        let changed = STYLES.replace("generate_box_style_methods(padding", "generate_new_thing(padding");
        assert!(styled(STYLED, &changed).is_err());
    }
}
