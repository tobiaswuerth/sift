use std::collections::{BTreeMap, BTreeSet};

use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprMethodCall, Macro, Token, UnOp};

use crate::sources::Source;
use crate::syntax::{Function, Parsed, functions, line};

pub const SILENT: &str = "a test that asserts nothing: assert what the scenario promises";
pub const WEAK: &str = "an assertion that holds for many values: compare with the value meant (assert_eq!)";
const ASSERTIONS: &[&str] = &["assert", "assert_eq", "assert_ne"];
const HELPER: &str = "assert_";
const WEAK_CALLS: &[&str] = &["is_ok", "is_some", "is_err", "is_none"];
const WEAK_PATTERNS: &[&str] = &[",Ok(_)", ",Err(_)", ",Some(_)", ",None"];
const SUITE: &str = "suite";

fn target(path: &str) -> Option<&str> {
    let inner = path.split_once("/tests/")?.1;
    match inner.split_once('/') {
        None => Some(inner.strip_suffix(".rs").unwrap_or(inner)),
        Some((folder, "main.rs")) => Some(folder),
        Some(_) => None,
    }
}

fn crowded(sources: &[Source]) -> Vec<String> {
    let mut targets: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for source in sources {
        if let Some(target) = target(&source.path) {
            targets.entry(source.package()).or_default().insert(target);
        }
    }
    let astray = targets.into_iter().filter(|(_, programs)| !(programs.len() == 1 && programs.contains(SUITE)));
    let said = |(package, programs): (String, BTreeSet<&str>)| {
        let listed = programs.into_iter().collect::<Vec<_>>().join(", ");
        format!(
            "{package} has the test programs {listed}: keep one, tests/suite/main.rs, with the others as its modules"
        )
    };
    astray.map(said).collect()
}

fn dense(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_whitespace()).collect()
}

fn weak(argument: &Expr) -> bool {
    if let Expr::MethodCall(call) = argument {
        return call.args.is_empty() && WEAK_CALLS.iter().any(|name| call.method == *name);
    }
    if let Expr::Unary(unary) = argument
        && matches!(unary.op, UnOp::Not(_))
    {
        return matches!(unary.expr.as_ref(), Expr::MethodCall(call) if call.args.is_empty() && call.method == "is_empty");
    }
    if let Expr::Macro(called) = argument
        && called.mac.path.is_ident("matches")
    {
        let text = dense(&called.mac.tokens.to_string());
        return WEAK_PATTERNS.iter().any(|pattern| text.ends_with(pattern));
    }
    false
}

fn first(called: &Macro) -> Option<Expr> {
    let arguments = called.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated).ok()?;
    arguments.into_iter().next()
}

struct Asserted<'a> {
    path: &'a str,
    count: usize,
    found: Vec<String>,
}

impl<'a> Visit<'a> for Asserted<'a> {
    fn visit_macro(&mut self, called: &'a Macro) {
        let Some(name) = called.path.segments.last().map(|last| last.ident.to_string()) else { return };
        if ASSERTIONS.contains(&name.as_str()) {
            self.count = self.count.saturating_add(1);
            if name == "assert" && first(called).is_some_and(|argument| weak(&argument)) {
                let at = line(called.bang_token.span);
                self.found.push(format!("{}:{at}: {WEAK}", self.path));
            }
        }
        visit::visit_macro(self, called);
    }

    fn visit_expr_call(&mut self, call: &'a ExprCall) {
        if let Expr::Path(named) = call.func.as_ref()
            && named.path.segments.last().is_some_and(|last| last.ident.to_string().starts_with(HELPER))
        {
            self.count = self.count.saturating_add(1);
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        if call.method.to_string().starts_with(HELPER) {
            self.count = self.count.saturating_add(1);
        }
        visit::visit_expr_method_call(self, call);
    }
}

#[must_use]
pub fn faults(sources: &[Source], parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = crowded(sources);
    for tree in parsed.iter().filter(|tree| tree.source.test()) {
        for function in functions(tree).into_iter().filter(Function::test) {
            let Some(block) = function.block else { continue };
            let mut asserted = Asserted { path: function.path, count: 0, found: Vec::new() };
            asserted.visit_block(block);
            if asserted.count == 0 {
                found.push(format!("{}:{}: {}: {SILENT}", function.path, function.line(), function.name()));
            }
            found.append(&mut asserted.found);
        }
    }
    found
}
