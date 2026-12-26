use quote::ToTokens;
use syn::visit::{self, Visit};
use syn::{BinOp, Block, Expr, Ident, Pat, PatTupleStruct, Stmt};

use crate::fallible::{Fallible, writes};
use crate::macros::every;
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

fn left(rest: &[Stmt], name: &Ident) -> Option<&'static str> {
    let (mut used, mut dropped) = (0_usize, 0_usize);
    let mut before = [String::new(), String::new()];
    for statement in rest {
        every(statement.to_token_stream(), &mut |token| {
            let shown = token.to_string();
            if *name == shown {
                used = used.saturating_add(1);
                dropped = dropped.saturating_add(usize::from(before == ["drop".to_owned(), format!("({name})")]));
            }
            before = [std::mem::take(&mut before[1]), shown];
        });
    }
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
