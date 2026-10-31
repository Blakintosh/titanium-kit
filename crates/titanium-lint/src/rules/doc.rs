//! TI-DOC-01: every public component of a doc crate (titanium) has rustdoc with `# Use when`, `# Don't use when` and
//! `# Example`, and appears in a `stories()` function somewhere in the crate.
//!
//! A component is a `pub struct` with an `impl Render`, `impl RenderOnce` or `impl IntoElement` (or
//! `#[derive(IntoElement)]`) in the same file. It "appears in a story" when a `fn stories` body names the type, or
//! calls a free function that returns it (`vstack()` for `Stack`).

use std::collections::{HashMap, HashSet};

use syn::visit::Visit;

use super::{FileCtx, line_of};
use crate::finding::Finding;

const SECTIONS: &[&str] = &["# Use when", "# Don't use when", "# Example"];

/// Every identifier the crate's `stories()` functions use, and which free functions return which type.
#[derive(Default)]
pub struct StoryIndex {
    named: HashSet<String>,
    constructors: HashMap<String, String>,
}

impl StoryIndex {
    pub fn from_sources<'s>(sources: impl IntoIterator<Item = &'s str>) -> Self {
        let mut index = Self::default();
        for source in sources {
            if !source.contains("fn ") {
                continue;
            }
            let Ok(file) = syn::parse_file(source) else { continue };
            let mut collector = Collector { index: &mut index, in_stories: 0 };
            collector.visit_file(&file);
        }
        index
    }

    fn has_story(&self, component: &str) -> bool {
        self.named.contains(component)
            || self.constructors.iter().any(|(function, returns)| returns == component && self.named.contains(function))
    }
}

struct Collector<'a> {
    index: &'a mut StoryIndex,
    in_stories: usize,
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if let syn::ReturnType::Type(_, ty) = &node.sig.output
            && let syn::Type::Path(path) = &**ty
            && let Some(last) = path.path.segments.last()
        {
            self.index.constructors.insert(node.sig.ident.to_string(), last.ident.to_string());
        }
        let stories = node.sig.ident.to_string().contains("stories");
        self.in_stories += usize::from(stories);
        syn::visit::visit_item_fn(self, node);
        self.in_stories -= usize::from(stories);
    }

    fn visit_ident(&mut self, ident: &'ast proc_macro2::Ident) {
        if self.in_stories > 0 {
            self.index.named.insert(ident.to_string());
        }
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if self.in_stories > 0 {
            collect_idents(node.tokens.clone(), &mut self.index.named);
        }
        syn::visit::visit_macro(self, node);
    }
}

fn collect_idents(tokens: proc_macro2::TokenStream, out: &mut HashSet<String>) {
    for token in tokens {
        match token {
            proc_macro2::TokenTree::Ident(ident) => {
                out.insert(ident.to_string());
            }
            proc_macro2::TokenTree::Group(group) => collect_idents(group.stream(), out),
            _ => {}
        }
    }
}

pub fn check(ctx: &FileCtx<'_>, out: &mut Vec<Finding>) {
    let mut rendered = HashSet::new();
    let mut structs = Vec::new();
    let mut gather = Gather { rendered: &mut rendered, structs: &mut structs };
    gather.visit_file(ctx.ast);
    for item in structs {
        let name = item.ident.to_string();
        let derives_element = item.attrs.iter().any(|a| a.path().is_ident("derive") && a.meta.require_list().is_ok_and(|l| l.tokens.to_string().contains("IntoElement")));
        if !rendered.contains(&name) && !derives_element {
            continue;
        }
        let docs = doc_text(&item.attrs).replace('’', "'");
        let missing: Vec<&str> = SECTIONS.iter().copied().filter(|section| !docs.lines().any(|l| l.trim() == *section)).collect();
        let line = line_of(item.ident.span());
        if !missing.is_empty() {
            out.push(ctx.finding(
                line,
                "TI-DOC-01",
                format!("component `{name}` has no {} in its rustdoc", missing.join(", ")),
                "add the sections: when to reach for it, when to pick something else (and what), and a short example",
            ));
        }
        if ctx.stories.is_some_and(|stories| !stories.has_story(&name)) {
            out.push(ctx.finding(
                line,
                "TI-DOC-01",
                format!("component `{name}` appears in no stories()"),
                "add a story for each of its states to the module's stories() (and to story::all())",
            ));
        }
    }
}

struct Gather<'a, 'ast> {
    rendered: &'a mut HashSet<String>,
    structs: &'a mut Vec<&'ast syn::ItemStruct>,
}

impl<'ast> Visit<'ast> for Gather<'_, 'ast> {
    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let renders = node
            .trait_
            .as_ref()
            .and_then(|(_, path, _)| path.segments.last())
            .is_some_and(|s| matches!(s.ident.to_string().as_str(), "Render" | "RenderOnce" | "IntoElement"));
        if renders
            && let syn::Type::Path(path) = &*node.self_ty
            && let Some(last) = path.path.segments.last()
        {
            self.rendered.insert(last.ident.to_string());
        }
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        if matches!(node.vis, syn::Visibility::Public(_)) {
            self.structs.push(node);
        }
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        // Private modules hold no public components.
        if matches!(node.vis, syn::Visibility::Public(_)) {
            syn::visit::visit_item_mod(self, node);
        }
    }

    fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {}
}

fn doc_text(attrs: &[syn::Attribute]) -> String {
    attrs
        .iter()
        .filter(|a| a.path().is_ident("doc"))
        .filter_map(|a| match &a.meta {
            syn::Meta::NameValue(nv) => match &nv.value {
                syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => Some(s.value()),
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The names of a file's public components: public structs that render. DESIGN.md's closed list is built from these.
pub fn components(ast: &syn::File) -> Vec<String> {
    let mut rendered = HashSet::new();
    let mut structs = Vec::new();
    Gather { rendered: &mut rendered, structs: &mut structs }.visit_file(ast);
    structs
        .into_iter()
        .filter(|item| {
            rendered.contains(&item.ident.to_string())
                || item
                    .attrs
                    .iter()
                    .any(|a| a.path().is_ident("derive") && a.meta.require_list().is_ok_and(|l| l.tokens.to_string().contains("IntoElement")))
        })
        .map(|item| item.ident.to_string())
        .collect()
}

/// A declaration's first rustdoc line, if it has one.
pub fn first_doc_line(attrs: &[syn::Attribute]) -> Option<String> {
    doc_text(attrs).lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}
