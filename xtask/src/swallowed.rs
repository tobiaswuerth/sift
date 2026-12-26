use quote::ToTokens;
use syn::visit::{self, Visit};
use syn::{BinOp, Block, Expr, ExprCall, Ident, Macro, Pat, PatTupleStruct, Stmt};

use crate::fallible::{Fallible, writes};
use crate::macros::{every, walk};
use crate::syntax::line;

pub struct Passed {
    pub kind: &'static str,
    pub line: usize,
}

#[derive(Default)]
struct Succeeding {
    found: bool,
}

impl<'a> Visit<'a> for Succeeding {
    fn visit_pat_tuple_struct(&mut self, pattern: &'a PatTupleStruct) {
        self.found |= pattern.path.is_ident("Ok");
        visit::visit_pat_tuple_struct(self, pattern);
    }
}

#[must_use]
pub fn ok_pattern(pattern: &Pat) -> bool {
    let mut succeeding = Succeeding::default();
    succeeding.visit_pat(pattern);
    succeeding.found
}

fn unnamed(pattern: &Pat) -> bool {
    if let Pat::Ident(named) = pattern {
        return named.ident.to_string().starts_with('_');
    }
    if let Pat::Type(typed) = pattern {
        return unnamed(&typed.pat);
    }
    matches!(pattern, Pat::Wild(_) | Pat::Rest(_))
}

#[must_use]
pub fn nameless<'p>(patterns: impl IntoIterator<Item = &'p Pat>) -> bool {
    patterns.into_iter().all(unnamed)
}

#[must_use]
pub fn bindings(condition: &Expr) -> Vec<&Pat> {
    if let Expr::Let(binding) = condition {
        return vec![binding.pat.as_ref()];
    }
    let Expr::Binary(chain) = condition else { return Vec::new() };
    if matches!(chain.op, BinOp::And(_)) {
        [bindings(&chain.left), bindings(&chain.right)].concat()
    } else {
        Vec::new()
    }
}

fn members(value: &Expr) -> Vec<&Expr> {
    if let Expr::Tuple(tuple) = value {
        return tuple.elems.iter().collect();
    }
    if let Expr::Array(array) = value {
        return array.elems.iter().collect();
    }
    if let Expr::Reference(borrowed) = value {
        return vec![&borrowed.expr];
    }
    if let Expr::Paren(inner) = value { vec![&inner.expr] } else { Vec::new() }
}

#[must_use]
pub fn fresh(argument: &Expr) -> bool {
    let made = matches!(argument, Expr::Call(_) | Expr::MethodCall(_)) || writes(argument);
    made || members(argument).into_iter().any(fresh)
}

#[must_use]
pub fn ignores_error(argument: &Expr) -> bool {
    let Expr::Closure(closure) = argument else { return false };
    closure.inputs.len() == 1 && closure.inputs.iter().all(|input| !matches!(input, Pat::Rest(_)) && unnamed(input))
}

#[derive(Default)]
struct Dropped {
    names: Vec<String>,
}

impl Dropped {
    fn gather(&mut self, value: &Expr) {
        if let Expr::Path(named) = value {
            self.names.extend(named.path.get_ident().map(ToString::to_string));
        }
        for member in members(value) {
            self.gather(member);
        }
    }
}

impl<'a> Visit<'a> for Dropped {
    fn visit_expr_call(&mut self, call: &'a ExprCall) {
        let drops = matches!(call.func.as_ref(), Expr::Path(named) if named.path.segments.last().is_some_and(|last| last.ident == "drop"));
        for argument in call.args.iter().filter(|_| drops) {
            self.gather(argument);
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}

fn left(rest: &[Stmt], name: &Ident) -> Option<&'static str> {
    let mut used = 0_usize;
    let mut dropped = Dropped::default();
    for statement in rest {
        every(statement.to_token_stream(), &mut |token| {
            used = used.saturating_add(usize::from(*name == token.to_string()));
        });
        dropped.visit_stmt(statement);
    }
    let dropped = dropped.names.iter().filter(|held| *name == **held).count();
    if used == 0 { Some("let _") } else { (used == dropped).then_some("drop") }
}

#[must_use]
pub fn unheard(block: &Block, fallible: &Fallible) -> Vec<Passed> {
    let mut found = Vec::new();
    let mut rest = block.stmts.as_slice();
    while let Some((statement, after)) = rest.split_first() {
        rest = after;
        let Stmt::Local(local) = statement else { continue };
        let Some(init) = local.init.as_ref().filter(|init| fallible.fails(&init.expr)) else { continue };
        let pattern = if let Pat::Type(typed) = &local.pat { typed.pat.as_ref() } else { &local.pat };
        let Pat::Ident(named) = pattern else { continue };
        let kind = left(rest, &named.ident).filter(|_| init.diverge.is_none());
        found.extend(kind.map(|kind| Passed { kind, line: line(local.let_token.span) }));
    }
    found
}
