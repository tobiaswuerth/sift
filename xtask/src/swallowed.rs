use syn::visit::{self, Visit};
use syn::{BinOp, Block, Expr, ExprAssign, ExprCall, ExprPath, Ident, LitStr, Macro, Pat, PatTupleStruct, Stmt};

use crate::fallible::{Fallible, writes};
use crate::macros::{captured, every, inside, walk};
use crate::syntax::line;

const OPTIONAL: &str = "ok";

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
        self.found |= pattern.path.segments.last().is_some_and(|last| last.ident == "Ok");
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
    if let Expr::Await(awaited) = value {
        return vec![&awaited.base];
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

    fn visit_expr_assign(&mut self, assigned: &'a ExprAssign) {
        if matches!(assigned.left.as_ref(), Expr::Infer(_)) {
            self.gather(&assigned.right);
        }
        visit::visit_expr_assign(self, assigned);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}

struct Used<'n> {
    name: &'n Ident,
    count: usize,
}

impl Used<'_> {
    const fn meet(&mut self, times: usize) {
        self.count = self.count.saturating_add(times);
    }
}

impl<'a> Visit<'a> for Used<'_> {
    fn visit_expr_path(&mut self, named: &'a ExprPath) {
        self.meet(usize::from(named.path.get_ident() == Some(self.name)));
        visit::visit_expr_path(self, named);
    }

    fn visit_lit_str(&mut self, text: &'a LitStr) {
        self.meet(captured(&text.value()).iter().filter(|held| *self.name == **held).count());
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        match inside(called) {
            Some(read) => read.visit(self),
            None => every(called.tokens.clone(), &mut |token| self.meet(usize::from(*self.name == token.to_string()))),
        }
    }
}

fn left(rest: &[Stmt], name: &Ident) -> Option<&'static str> {
    let mut used = Used { name, count: 0 };
    let mut dropped = Dropped::default();
    for statement in rest {
        used.visit_stmt(statement);
        dropped.visit_stmt(statement);
    }
    let dropped = dropped.names.iter().filter(|held| *name == **held).count();
    if used.count == 0 { Some("let _") } else { (used.count == dropped).then_some("drop") }
}

struct Beheld<'a> {
    name: &'a Ident,
    value: &'a Expr,
}

fn bound<'a>(pattern: &'a Pat, value: &'a Expr) -> Vec<Beheld<'a>> {
    let pattern = if let Pat::Type(typed) = pattern { typed.pat.as_ref() } else { pattern };
    match (pattern, value) {
        (Pat::Ident(named), _) => vec![Beheld { name: &named.ident, value }],
        (Pat::Tuple(names), Expr::Tuple(values)) => {
            names.elems.iter().zip(&values.elems).flat_map(|(part, given)| bound(part, given)).collect()
        }
        _ => Vec::new(),
    }
}

#[must_use]
pub fn emptied(value: &Expr) -> Option<Passed> {
    if let Expr::Paren(inner) = value {
        return emptied(&inner.expr);
    }
    let Expr::MethodCall(call) = value else { return None };
    let lost = call.method == OPTIONAL && Fallible::conversion(&call.receiver);
    lost.then(|| Passed { kind: OPTIONAL, line: line(call.method.span()) })
}

fn thrown(statement: &Stmt) -> Option<Passed> {
    if let Stmt::Expr(value, Some(_)) = statement {
        return emptied(value);
    }
    let Stmt::Local(local) = statement else { return None };
    let pattern = if let Pat::Type(typed) = &local.pat { typed.pat.as_ref() } else { &local.pat };
    local.init.as_ref().filter(|_| matches!(pattern, Pat::Wild(_))).and_then(|init| emptied(&init.expr))
}

#[must_use]
pub fn unheard(block: &Block, fallible: &Fallible) -> Vec<Passed> {
    let mut found = Vec::new();
    let mut rest = block.stmts.as_slice();
    while let Some((statement, after)) = rest.split_first() {
        rest = after;
        found.extend(thrown(statement));
        let Stmt::Local(local) = statement else { continue };
        let Some(init) = local.init.as_ref().filter(|init| init.diverge.is_none()) else { continue };
        for Beheld { name, value } in bound(&local.pat, &init.expr) {
            let Some(kind) = left(rest, name) else { continue };
            let failing = fallible.fails(value).then(|| Passed { kind, line: line(local.let_token.span) });
            found.extend(failing.or_else(|| emptied(value)));
        }
    }
    found
}
