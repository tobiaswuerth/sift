use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{Expr, ExprMethodCall, ItemConst, Lit, Macro};

use crate::macros::walk;
use crate::syntax::{Parsed, line};

pub const LOOPED: &str = "a lookup turned into a loop hides its branch: write `let Some(..) = .. else { return };` \
                          or `if let`, and split the function if it then holds too many paths";
pub const PICKED: &str = "one element picked by skip and take: look it up with get or get_mut";
const TURNED: &[&str] = &["into_iter", "iter", "iter_mut"];
const LOOKUPS: &[&str] =
    &["find", "first", "first_mut", "get", "get_mut", "last", "last_mut", "next", "nth", "pop", "position", "remove"];
const EMPTIED: &str = "take";
const PASSED_OVER: &[&str] = &["skip"];
const ONE: &str = "1";

struct Hidden {
    line: usize,
    said: &'static str,
}

#[derive(Default)]
struct Ones {
    names: BTreeSet<String>,
}

impl<'a> Visit<'a> for Ones {
    fn visit_item_const(&mut self, item: &'a ItemConst) {
        if one(Some(&item.expr), &BTreeSet::new()) {
            self.names.insert(item.ident.to_string());
        }
    }
}

struct Lookups {
    ones: BTreeSet<String>,
    hidden: Vec<Hidden>,
}

fn called<'a>(receiver: &'a Expr, names: &[&str]) -> Option<&'a ExprMethodCall> {
    let Expr::MethodCall(call) = receiver else { return None };
    names.contains(&call.method.to_string().as_str()).then_some(call)
}

fn looked_up(turned: &ExprMethodCall) -> bool {
    let emptied = called(&turned.receiver, &[EMPTIED]).is_some_and(|taken| taken.args.is_empty());
    emptied || called(&turned.receiver, LOOKUPS).is_some()
}

fn one(argument: Option<&Expr>, ones: &BTreeSet<String>) -> bool {
    if let Some(Expr::Path(named)) = argument {
        return named.path.segments.last().is_some_and(|last| ones.contains(&last.ident.to_string()));
    }
    let Some(Expr::Lit(literal)) = argument else { return false };
    matches!(&literal.lit, Lit::Int(number) if number.base10_digits() == ONE)
}

impl<'a> Visit<'a> for Lookups {
    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        let name = call.method.to_string();
        let at = line(call.method.span());
        if name == "for_each" && called(&call.receiver, TURNED).is_some_and(looked_up) {
            self.hidden.push(Hidden { line: at, said: LOOPED });
        }
        if name == EMPTIED && one(call.args.first(), &self.ones) && called(&call.receiver, PASSED_OVER).is_some() {
            self.hidden.push(Hidden { line: at, said: PICKED });
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| !tree.source.test()) {
        let mut ones = Ones::default();
        ones.visit_file(&tree.file);
        let mut lookups = Lookups { ones: ones.names, hidden: Vec::new() };
        lookups.visit_file(&tree.file);
        let path = &tree.source.path;
        found.extend(lookups.hidden.into_iter().map(|hidden| format!("{path}:{}: {}", hidden.line, hidden.said)));
    }
    found
}
