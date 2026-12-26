use syn::visit::{self, Visit};
use syn::{BinOp, Expr, ExprCall, ExprIf, ExprMethodCall, ItemFn, Local, Pat, PatTupleStruct};

use crate::allowed::Allowed;
use crate::imports::{Renames, Resolver};
use crate::paths::path_line;
use crate::syntax::{Function, Loose, Parsed, functions, line, loose};

pub const UNBOUND_WAIT: &str = "waits without a deadline: use the form with a timeout";
pub const SWALLOWED: &str = "turns an error into nothing: pass it on with its cause";
pub const TEARDOWN: &str = "turns an error into nothing where a drop cannot pass it on: let a close of the type pass \
                            it on, and the reviewer lists the drop with its reason in xtask/src/allowed.rs";
pub const UNNEEDED: &str = "is listed in xtask/src/allowed.rs and nothing there needs it: remove the entry";
const DROP: &str = "::drop";
pub const OR_LISTED: &str = "or the reviewer lists the place with its reason in xtask/src/allowed.rs";
const WAITING: &[&str] = &["wait", "wait_while"];
const WAITING_BARE: &[&str] = &["recv", "join", "accept", "incoming", "output", "wait_with_output"];
const UNBOUNDED: &[&str] = &["channel", "unbounded_channel"];
const STREAMS: &[&str] = &["TcpStream", "UnixStream"];

struct Found {
    kind: String,
    line: usize,
    said: &'static str,
}

struct Hazards<'r> {
    resolver: &'r Resolver<'r>,
    found: Vec<Found>,
}

impl Hazards<'_> {
    fn note(&mut self, kind: &str, at: usize, said: &'static str) {
        self.found.push(Found { kind: kind.to_owned(), line: at, said });
    }

    fn judge_call(&mut self, names: &[&str], call: &ExprCall, at: usize) {
        if matches!(names, ["drop"] | ["std", "mem", "drop"]) && fresh(call.args.first()) {
            self.note("drop", at, SWALLOWED);
        }
        if let [.., before, last] = names
            && *last == "connect"
            && STREAMS.contains(before)
        {
            self.note(last, at, UNBOUND_WAIT);
        }
        if let Some(last) = names.last().filter(|last| UNBOUNDED.contains(last)) {
            self.note(last, at, UNBOUND_WAIT);
        }
    }
}

fn ok_pattern(pattern: &Pat) -> bool {
    matches!(pattern, Pat::TupleStruct(tuple) if tuple.path.is_ident("Ok"))
}

fn unnamed(pattern: &Pat) -> bool {
    if let Pat::Ident(named) = pattern {
        return named.ident.to_string().starts_with('_');
    }
    matches!(pattern, Pat::Wild(_) | Pat::Rest(_))
}

fn bindings(condition: &Expr) -> Vec<&Pat> {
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

const fn fresh(argument: Option<&Expr>) -> bool {
    matches!(argument, Some(Expr::Call(_) | Expr::MethodCall(_)))
}

fn ignores_error(argument: &Expr) -> bool {
    let Expr::Closure(closure) = argument else { return false };
    let [only] = closure.inputs.iter().collect::<Vec<_>>()[..] else { return false };
    if let Pat::Ident(named) = only {
        return named.ident.to_string().starts_with('_');
    }
    matches!(only, Pat::Wild(_))
}

impl<'a> Visit<'a> for Hazards<'_> {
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
            let at = path_line(&named.path);
            for resolved in self.resolver.resolved(&named.path) {
                self.judge_call(&resolved.split("::").collect::<Vec<_>>(), call, at);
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
        if branch.else_branch.is_none() && bindings(&branch.cond).into_iter().any(ok_pattern) {
            self.note("if let Ok", line(branch.if_token.span), SWALLOWED);
        }
        visit::visit_expr_if(self, branch);
    }

    fn visit_pat_tuple_struct(&mut self, pattern: &'a PatTupleStruct) {
        let wild = pattern.elems.iter().all(unnamed);
        if pattern.path.is_ident("Err") && wild {
            let at = pattern.path.segments.first().map_or(0, |first| line(first.ident.span()));
            self.note("Err(_)", at, SWALLOWED);
        }
        visit::visit_pat_tuple_struct(self, pattern);
    }
}

struct Leave<'a> {
    allowed: &'a [Allowed],
    needed: Vec<bool>,
}

impl Leave<'_> {
    fn given(&mut self, place: &str, kind: &str) -> bool {
        let at = self.allowed.iter().position(|entry| entry.place == place && entry.kind == kind);
        if let Some(needed) = at.and_then(|at| self.needed.get_mut(at)) {
            *needed = true;
        }
        at.is_some()
    }

    fn unneeded(&self, parsed: &[Parsed<'_>]) -> Vec<String> {
        let file = |place: &'static str| place.split_once(' ').map_or(place, |(file, _)| file);
        let idle = self.allowed.iter().zip(&self.needed).filter(|(_, needed)| !**needed);
        let present = idle.filter(|(entry, _)| parsed.iter().any(|tree| tree.source.path == file(entry.place)));
        present.map(|(entry, _)| format!("{} {} {UNNEEDED}", entry.place, entry.kind)).collect()
    }
}

fn function_faults(function: &Function<'_>, resolver: &Resolver<'_>, leave: &mut Leave<'_>) -> Vec<String> {
    let Some(block) = function.block else { return Vec::new() };
    let mut hazards = Hazards { resolver, found: Vec::new() };
    hazards.visit_block(block);
    told(&Spot { path: function.path, titled: function.titled() }, hazards.found, leave)
}

fn loose_faults(path: &str, held: Loose<'_>, resolver: &Resolver<'_>, leave: &mut Leave<'_>) -> Vec<String> {
    let mut hazards = Hazards { resolver, found: Vec::new() };
    hazards.visit_expr(held.value);
    told(&Spot { path, titled: held.name }, hazards.found, leave)
}

struct Spot<'a> {
    path: &'a str,
    titled: String,
}

fn told(spot: &Spot<'_>, hazards: Vec<Found>, leave: &mut Leave<'_>) -> Vec<String> {
    let Spot { path, titled } = spot;
    let place = format!("{path} {titled}");
    let mut said = Vec::new();
    for found in hazards {
        if leave.given(&place, &found.kind) {
            continue;
        }
        let (at, kind) = (found.line, &found.kind);
        said.push(if found.said == SWALLOWED && titled.ends_with(DROP) {
            format!("{path}:{at}: {titled}: {kind}: {TEARDOWN}")
        } else {
            format!("{path}:{at}: {titled}: {kind}: {}, {OR_LISTED}", found.said)
        });
    }
    said
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], allowed: &[Allowed]) -> Vec<String> {
    let product =
        |tree: &&Parsed<'_>| tree.source.path.starts_with("crates/") && !tree.source.test() && !tree.source.support();
    let renames = Renames::of(parsed);
    let mut leave = Leave { allowed, needed: vec![false; allowed.len()] };
    let mut found = Vec::new();
    for tree in parsed.iter().filter(product) {
        let resolver = Resolver::of(tree, &renames);
        for function in functions(tree) {
            found.extend(function_faults(&function, &resolver, &mut leave));
        }
        for held in loose(tree) {
            found.extend(loose_faults(&tree.source.path, held, &resolver, &mut leave));
        }
    }
    found.extend(leave.unneeded(parsed));
    found
}
