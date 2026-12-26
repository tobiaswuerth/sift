use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Expr, ExprIf, ImplItemFn, ItemFn, Macro, Stmt, TraitItemFn, UnOp};

use crate::macros::walk;
use crate::syntax::{Parsed, line};

const MATCH_MACRO: &str = "matches";

pub const OUTSIDE: &str = "logic outside a function owes no mutants and no check counts its paths: put it into a \
                           function and name that here";
const CHOOSING: &str = "cfg";

#[derive(Default)]
struct Outside {
    closed: bool,
    lines: Vec<usize>,
}

fn by_platform(branch: &ExprIf) -> bool {
    matches!(branch.cond.as_ref(), Expr::Macro(asked) if asked.mac.path.is_ident(CHOOSING))
}

impl Outside {
    fn logical(&self, value: &Expr) -> bool {
        if let Expr::Block(block) = value {
            return self.closed || !matches!(block.block.stmts.as_slice(), [Stmt::Expr(_, None)]);
        }
        if let Expr::If(branch) = value {
            return self.closed || !by_platform(branch);
        }
        let computes = matches!(value, Expr::Assign(_) | Expr::Binary(_))
            || matches!(value, Expr::Unary(turned) if !matches!(turned.op, UnOp::Deref(_)));
        let branches = matches!(value, Expr::ForLoop(_) | Expr::Loop(_) | Expr::Match(_) | Expr::While(_));
        branches || matches!(value, Expr::Const(_) | Expr::Unsafe(_)) || (self.closed && computes)
    }
}

impl<'a> Visit<'a> for Outside {
    fn visit_item_fn(&mut self, _judged: &'a ItemFn) {}

    fn visit_impl_item_fn(&mut self, _judged: &'a ImplItemFn) {}

    fn visit_trait_item_fn(&mut self, _judged: &'a TraitItemFn) {}

    fn visit_macro(&mut self, called: &'a Macro) {
        if called.path.is_ident(MATCH_MACRO) {
            self.lines.push(line(called.span()));
        }
        walk(self, called);
    }

    fn visit_expr(&mut self, value: &'a Expr) {
        if self.logical(value) {
            self.lines.push(line(value.span()));
            return;
        }
        let before = self.closed;
        self.closed |= matches!(value, Expr::Closure(_));
        visit::visit_expr(self, value);
        self.closed = before;
    }
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed {
        let mut outside = Outside::default();
        outside.visit_file(&tree.file);
        found.extend(outside.lines.into_iter().map(|at| format!("{}:{at}: {OUTSIDE}", tree.source.path)));
    }
    found
}
