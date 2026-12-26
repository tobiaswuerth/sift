use syn::visit::{self, Visit};
use syn::{BinOp, ExprBinary, ExprForLoop, ExprIf, ExprMatch, ExprWhile, ItemFn, Local, Macro, PatGuard};

use crate::macros::walk;
use crate::syntax::{Parsed, functions};

pub const MOST_PATHS: usize = 10;

struct Paths(usize);

impl<'a> Visit<'a> for Paths {
    fn visit_expr_if(&mut self, branch: &'a ExprIf) {
        self.0 = self.0.saturating_add(1);
        visit::visit_expr_if(self, branch);
    }

    fn visit_expr_while(&mut self, repeated: &'a ExprWhile) {
        self.0 = self.0.saturating_add(1);
        visit::visit_expr_while(self, repeated);
    }

    fn visit_expr_for_loop(&mut self, repeated: &'a ExprForLoop) {
        self.0 = self.0.saturating_add(1);
        visit::visit_expr_for_loop(self, repeated);
    }

    fn visit_expr_match(&mut self, matched: &'a ExprMatch) {
        self.0 = self.0.saturating_add(matched.arms.len().saturating_sub(1));
        visit::visit_expr_match(self, matched);
    }

    fn visit_pat_guard(&mut self, guarded: &'a PatGuard) {
        self.0 = self.0.saturating_add(1);
        visit::visit_pat_guard(self, guarded);
    }

    fn visit_expr_binary(&mut self, binary: &'a ExprBinary) {
        if matches!(binary.op, BinOp::And(_) | BinOp::Or(_)) {
            self.0 = self.0.saturating_add(1);
        }
        visit::visit_expr_binary(self, binary);
    }

    fn visit_local(&mut self, local: &'a Local) {
        if local.init.as_ref().is_some_and(|init| init.diverge.is_some()) {
            self.0 = self.0.saturating_add(1);
        }
        visit::visit_local(self, local);
    }

    fn visit_item_fn(&mut self, _nested: &'a ItemFn) {}

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| !tree.source.test()) {
        for function in functions(tree) {
            let Some(block) = function.block else { continue };
            let mut paths = Paths(1);
            paths.visit_block(block);
            if paths.0 > MOST_PATHS {
                let (path, line, titled, counted) = (function.path, function.line(), function.titled(), paths.0);
                found.push(format!("{path}:{line}: {titled} has {counted} paths, the most is {MOST_PATHS}: split it"));
            }
        }
    }
    found
}
