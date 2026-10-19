//! TI-REN-01/02/03: what `fn render` (of `impl Render` and `impl RenderOnce`) must not do during the frame.
//!
//! Only closures that run during the frame are checked: those handed to iterator adapters (`map`, `filter_map`, …)
//! and to builders that call them at once (`when`, `map_or_else`, …). Every other closure (event handlers,
//! `cx.listener`, tasks, a handler kept in a `let`) runs later, so the rules skip it. TI-REN-03 also watches for
//! `format!` in the iterator closures. TI-REN-02 reports an entity update only when its result is thrown away.

use syn::visit::Visit;

use super::{FileCtx, line_of};
use crate::finding::Finding;

pub fn check(ctx: &FileCtx<'_>, out: &mut Vec<Finding>) {
    let mut finder = RenderFinder { ctx, out };
    finder.visit_file(ctx.ast);
}

struct RenderFinder<'a, 'b> {
    ctx: &'a FileCtx<'a>,
    out: &'b mut Vec<Finding>,
}

impl<'ast> Visit<'ast> for RenderFinder<'_, '_> {
    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let renders = node
            .trait_
            .as_ref()
            .and_then(|(_, path, _)| path.segments.last())
            .is_some_and(|s| s.ident == "Render" || s.ident == "RenderOnce");
        if renders {
            for item in &node.items {
                if let syn::ImplItem::Fn(f) = item
                    && f.sig.ident == "render"
                {
                    let mut body = RenderBody { ctx: self.ctx, out: self.out, iterator_depth: 0 };
                    body.visit_block(&f.block);
                }
            }
        }
        syn::visit::visit_item_impl(self, node);
    }
}

struct RenderBody<'a, 'b> {
    ctx: &'a FileCtx<'a>,
    out: &'b mut Vec<Finding>,
    /// How many iterator-adapter closures we are inside.
    iterator_depth: usize,
}

/// Methods that call their closure before returning (besides the iterator adapters).
const IMMEDIATE: &[&str] = &[
    "when", "when_some", "when_none", "when_else", "map_or", "map_or_else", "unwrap_or_else", "and_then", "or_else",
    "then", "get_or_insert_with", "is_some_and", "is_none_or", "is_ok_and",
];

const ITERATOR_ADAPTERS: &[&str] = &[
    "map", "filter_map", "flat_map", "for_each", "filter", "fold", "any", "all", "find", "find_map", "inspect",
    "take_while", "skip_while", "position", "max_by_key", "min_by_key", "map_while", "scan", "partition",
];

impl RenderBody<'_, '_> {
    fn push(&mut self, line: usize, rule: &'static str, message: String, fix: &str) {
        self.out.push(self.ctx.finding(line, rule, message, fix));
    }

    fn check_path_call(&mut self, path: &syn::Path, line: usize) {
        let segments: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        let text = segments.join("::");
        let first = segments.first().map(String::as_str).unwrap_or("");
        let last = segments.last().map(String::as_str).unwrap_or("");
        let io = matches!(segments.as_slice(), [s, m, ..] if s == "std" && (m == "fs" || m == "process"))
            || (first == "fs" && segments.len() > 1)
            || text.ends_with("thread::sleep")
            || text.ends_with("Command::new");
        if io {
            self.push(line, "TI-REN-01", format!("`{text}` in render"), "do IO on a background task and keep the result on the entity");
        } else if last == "block_on" {
            self.push(line, "TI-REN-01", format!("`{text}` blocks the frame"), "spawn the work and render its last result");
        } else if self.ctx.settings.services.contains(first) && !last.starts_with("spawn") {
            self.push(line, "TI-REN-01", format!("`{text}` calls the services crate from render"), "call it from an action or a task, and keep the result on the entity");
        }
    }
}

impl<'ast> Visit<'ast> for RenderBody<'_, '_> {
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let method = node.method.to_string();
        let line = line_of(node.method.span());
        let args = node.args.len();
        match (method.as_str(), args) {
            ("lock" | "try_lock" | "read" | "write" | "try_read" | "try_write", 0) => self.push(
                line,
                "TI-REN-01",
                format!("`.{method}()` takes a lock in render"),
                "keep the state on the entity (no locks in the UI), and copy what the frame needs when it changes",
            ),
            ("wait" | "join" | "recv", 0) | ("block_on", _) => {
                self.push(line, "TI-REN-01", format!("`.{method}()` blocks the frame"), "spawn the work and render its last result")
            }
            ("notify", 0) => self.push(
                line,
                "TI-REN-02",
                "`notify()` in render schedules another render".into(),
                "notify where the state changes (an action, a task's result, an observer), not in render",
            ),
            _ => {}
        }
        if method.starts_with("sort") {
            self.push(line, "TI-REN-03", format!("`.{method}..()` in render sorts every frame"), "keep the data sorted on the entity when it changes");
        }
        if method == "collect" && collects_vec(node.turbofish.as_ref()) {
            self.push(line, "TI-REN-03", "`.collect::<Vec<_>>()` in render allocates every frame".into(), "derive the Vec on the entity when the data changes, or pass the iterator on");
        }

        self.visit_expr(&node.receiver);
        let adapter = ITERATOR_ADAPTERS.contains(&method.as_str());
        let immediate = adapter || IMMEDIATE.contains(&method.as_str());
        for arg in &node.args {
            match arg {
                syn::Expr::Closure(closure) if immediate => {
                    self.iterator_depth += usize::from(adapter);
                    syn::visit::visit_expr_closure(self, closure);
                    self.iterator_depth -= usize::from(adapter);
                }
                other => self.visit_expr(other),
            }
        }
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*node.func {
            let line = path.path.segments.last().map_or(1, |s| line_of(s.ident.span()));
            self.check_path_call(&path.path, line);
        }
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if self.iterator_depth > 0 && node.path.segments.last().is_some_and(|s| s.ident == "format") {
            self.push(
                line_of(node.path.segments.last().map_or_else(proc_macro2::Span::call_site, |s| s.ident.span())),
                "TI-REN-03",
                "`format!` in an iterator closure allocates a string per item per frame".into(),
                "format once on the entity when the data changes, and render the stored strings",
            );
        }
    }

    /// An update whose result is thrown away (`entity.update(cx, |s, _| s.seen = true);`) is there for its side
    /// effect: it changes state. One whose result is used (`editor.update(cx, |e, cx| e.inspector_element(cx))`)
    /// renders through another entity, which needs its `Context` for listeners, and isn't reported.
    fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
        if let syn::Stmt::Expr(syn::Expr::MethodCall(call), Some(_)) = node {
            let method = call.method.to_string();
            let is_update = matches!(method.as_str(), "update_in" | "update_entity" | "update_global")
                || (method == "update" && call.args.len() >= 2);
            if is_update {
                self.push(
                    line_of(call.method.span()),
                    "TI-REN-02",
                    format!("`.{method}(..)` changes state in render"),
                    "change state in actions and tasks; render only reads",
                );
            }
        }
        syn::visit::visit_stmt(self, node);
    }

    fn visit_local(&mut self, node: &'ast syn::Local) {
        if let (syn::Pat::Type(typed), Some(init)) = (&node.pat, &node.init)
            && matches!(&*typed.ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Vec"))
            && let syn::Expr::MethodCall(call) = &*init.expr
            && call.method == "collect"
        {
            self.push(line_of(call.method.span()), "TI-REN-03", "collecting into a Vec in render allocates every frame".into(), "derive the Vec on the entity when the data changes, or pass the iterator on");
        }
        syn::visit::visit_local(self, node);
    }

    // Closures run later unless an immediate caller visits them above; async blocks are spawned work; nested fns are
    // their own code. None of them runs in the frame.
    fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
    fn visit_item(&mut self, _: &'ast syn::Item) {}
}

fn collects_vec(turbofish: Option<&syn::AngleBracketedGenericArguments>) -> bool {
    turbofish.is_some_and(|t| {
        t.args.iter().any(|arg| {
            matches!(arg, syn::GenericArgument::Type(syn::Type::Path(p)) if p.path.segments.last().is_some_and(|s| s.ident == "Vec"))
        })
    })
}
