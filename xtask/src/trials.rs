use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::TokenStream;
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprMethodCall, Macro, Pat, Token, UnOp};

use crate::sources::Source;
use crate::syntax::{Function, Parsed, functions, line};

pub const SILENT: &str = "a test that asserts nothing: assert what the scenario promises";
pub const WEAK: &str = "an assertion that holds for many values: compare with the value meant (assert_eq!)";
const ASSERTIONS: &[&str] = &["assert", "assert_eq", "assert_ne"];
const HELPER: &str = "assert_";
const WEAK_CALLS: &[&str] = &["is_ok", "is_some", "is_err", "is_none"];
const WRAPPERS: &[&str] = &["Ok", "Err", "Some"];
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
        return matched_pattern(called.mac.tokens.clone()).is_some_and(|pattern| loose(&pattern));
    }
    false
}

fn loose(pattern: &Pat) -> bool {
    if let Pat::Or(choice) = pattern {
        return choice.cases.iter().all(loose);
    }
    if let Pat::TupleStruct(wrapped) = pattern {
        let known = WRAPPERS.iter().any(|name| wrapped.path.is_ident(name));
        return known && wrapped.elems.iter().all(|element| matches!(element, Pat::Wild(_) | Pat::Rest(_)));
    }
    if let Pat::Ident(named) = pattern {
        return named.ident == "None";
    }
    matches!(pattern, Pat::Wild(_))
}

fn matched_pattern(tokens: TokenStream) -> Option<Pat> {
    let parser = |input: ParseStream<'_>| {
        input.parse::<Expr>()?;
        input.parse::<Token![,]>()?;
        let pattern = Pat::parse_multi_with_leading_vert(input)?;
        let guarded = !input.is_empty();
        input.parse::<TokenStream>()?;
        Ok((!guarded).then_some(pattern))
    };
    parser.parse2(tokens).ok().flatten()
}

fn first(called: &Macro) -> Option<Expr> {
    let arguments = called.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated).ok()?;
    arguments.into_iter().next()
}

struct Asserted<'a, 'h> {
    path: &'a str,
    helpers: &'h BTreeSet<String>,
    count: usize,
    found: Vec<String>,
}

impl<'a> Visit<'a> for Asserted<'a, '_> {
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
            && named.path.segments.last().is_some_and(|last| self.helpers.contains(&last.ident.to_string()))
        {
            self.count = self.count.saturating_add(1);
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        if self.helpers.contains(&call.method.to_string()) {
            self.count = self.count.saturating_add(1);
        }
        visit::visit_expr_method_call(self, call);
    }
}

fn asserted<'a, 'h>(function: &Function<'a>, helpers: &'h BTreeSet<String>) -> Asserted<'a, 'h> {
    let mut asserted = Asserted { path: function.path, helpers, count: 0, found: Vec::new() };
    if let Some(block) = function.block {
        asserted.visit_block(block);
    }
    asserted
}

fn asserting(parsed: &[Parsed<'_>]) -> BTreeSet<String> {
    let kept = |tree: &&Parsed<'_>| tree.source.test() || tree.source.support();
    let named = |function: &Function<'_>| function.name().starts_with(HELPER);
    let helpers: Vec<Function<'_>> = parsed.iter().filter(kept).flat_map(functions).filter(named).collect();
    let mut known = BTreeSet::new();
    loop {
        let fresh = |helper: &&Function<'_>| !known.contains(&helper.name()) && asserted(helper, &known).count > 0;
        let grown: Vec<String> = helpers.iter().filter(fresh).map(Function::name).collect();
        if grown.is_empty() {
            return known;
        }
        known.extend(grown);
    }
}

#[must_use]
pub fn faults(sources: &[Source], parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = crowded(sources);
    let helpers = asserting(parsed);
    for tree in parsed.iter().filter(|tree| tree.source.test()) {
        for function in functions(tree).into_iter().filter(Function::test) {
            let mut asserted = asserted(&function, &helpers);
            if asserted.count == 0 {
                found.push(format!("{}:{}: {}: {SILENT}", function.path, function.line(), function.name()));
            }
            found.append(&mut asserted.found);
        }
    }
    found
}
