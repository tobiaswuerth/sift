use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprIf, ExprMethodCall, ItemFn, Local, Pat, PatTupleStruct};

use crate::allowed::Allowed;
use crate::syntax::{Function, Parsed, functions, line};

pub const UNBOUND_WAIT: &str = "waits without a deadline: use the form with a timeout";
pub const SWALLOWED: &str = "turns an error into nothing: pass it on";
pub const OR_LISTED: &str = "or the reviewer lists the place with its reason in xtask/src/allowed.rs";
const WAITING: &[&str] = &["wait", "wait_while"];
const WAITING_BARE: &[&str] = &["recv", "join", "accept"];
const UNBOUNDED: &[&str] = &["channel", "unbounded_channel"];
const STREAMS: &[&str] = &["TcpStream", "UnixStream"];

struct Found {
    kind: String,
    line: usize,
    said: &'static str,
}

#[derive(Default)]
struct Hazards {
    found: Vec<Found>,
}

impl Hazards {
    fn note(&mut self, kind: &str, at: usize, said: &'static str) {
        self.found.push(Found { kind: kind.to_owned(), line: at, said });
    }
}

fn ok_pattern(pattern: &Pat) -> bool {
    matches!(pattern, Pat::TupleStruct(tuple) if tuple.path.is_ident("Ok"))
}

fn ignores_error(argument: &Expr) -> bool {
    let Expr::Closure(closure) = argument else { return false };
    let [only] = closure.inputs.iter().collect::<Vec<_>>()[..] else { return false };
    if let Pat::Ident(named) = only {
        return named.ident.to_string().starts_with('_');
    }
    matches!(only, Pat::Wild(_))
}

impl<'a> Visit<'a> for Hazards {
    fn visit_item_fn(&mut self, _nested: &'a ItemFn) {}

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        let name = call.method.to_string();
        let at = line(call.method.span());
        let bare = call.args.is_empty();
        if WAITING.contains(&name.as_str()) || (bare && WAITING_BARE.contains(&name.as_str())) {
            self.note(&name, at, UNBOUND_WAIT);
        }
        if bare && name == "ok" {
            self.note(&name, at, SWALLOWED);
        }
        if name == "unwrap_or_else" && call.args.first().is_some_and(ignores_error) {
            self.note(&name, at, SWALLOWED);
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'a ExprCall) {
        if let Expr::Path(named) = call.func.as_ref() {
            let names: Vec<String> = named.path.segments.iter().map(|segment| segment.ident.to_string()).collect();
            let at = named.path.segments.last().map_or(0, |last| line(last.ident.span()));
            if let [.., before, last] = names.as_slice()
                && last == "connect"
                && STREAMS.contains(&before.as_str())
            {
                self.note(last, at, UNBOUND_WAIT);
            }
            if let Some(last) = names.last().filter(|last| UNBOUNDED.contains(&last.as_str())) {
                self.note(last, at, UNBOUND_WAIT);
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_local(&mut self, local: &'a Local) {
        if local.init.as_ref().is_some_and(|init| init.diverge.is_some()) && ok_pattern(&local.pat) {
            self.note("let Ok else", line(local.let_token.span), SWALLOWED);
        }
        visit::visit_local(self, local);
    }

    fn visit_expr_if(&mut self, branch: &'a ExprIf) {
        if branch.else_branch.is_none()
            && let Expr::Let(binding) = branch.cond.as_ref()
            && ok_pattern(&binding.pat)
        {
            self.note("if let Ok", line(branch.if_token.span), SWALLOWED);
        }
        visit::visit_expr_if(self, branch);
    }

    fn visit_pat_tuple_struct(&mut self, pattern: &'a PatTupleStruct) {
        let wild = pattern.elems.iter().all(|element| matches!(element, Pat::Wild(_)));
        if pattern.path.is_ident("Err") && wild {
            let at = pattern.path.segments.first().map_or(0, |first| line(first.ident.span()));
            self.note("Err(_)", at, SWALLOWED);
        }
        visit::visit_pat_tuple_struct(self, pattern);
    }
}

fn listed(allowed: &[Allowed], place: &str, kind: &str) -> bool {
    allowed.iter().any(|entry| entry.place == place && entry.kind == kind)
}

fn function_faults(function: &Function<'_>, allowed: &[Allowed]) -> Vec<String> {
    let Some(block) = function.block else { return Vec::new() };
    let mut hazards = Hazards::default();
    hazards.visit_block(block);
    let place = format!("{} {}", function.path, function.titled());
    let open = hazards.found.into_iter().filter(|found| !listed(allowed, &place, &found.kind));
    let said = |found: Found| {
        let (path, titled) = (function.path, function.titled());
        format!("{path}:{}: {titled}: {}: {}, {OR_LISTED}", found.line, found.kind, found.said)
    };
    open.map(said).collect()
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], allowed: &[Allowed]) -> Vec<String> {
    let product =
        |tree: &&Parsed<'_>| tree.source.path.starts_with("crates/") && !tree.source.test() && !tree.source.support();
    let mut found = Vec::new();
    for tree in parsed.iter().filter(product) {
        for function in functions(tree) {
            found.extend(function_faults(&function, allowed));
        }
    }
    found
}
