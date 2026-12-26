use syn::visit::{self, Visit};
use syn::{
    Arm, Block, Expr, ExprAssign, ExprAwait, ExprCall, ExprForLoop, ExprIf, ExprMatch, ExprMethodCall, ExprPath,
    ExprWhile, ItemFn, Local, Macro, Pat, PatTupleStruct, Stmt,
};

use crate::allowed::Allowed;
use crate::fallible::Fallible;
use crate::imports::{Renames, Resolver};
use crate::macros::walk;
use crate::paths::{path_line, references};
use crate::receivers::Receivers;
use crate::swallowed::{bindings, emptied, fresh, ignores_error, nameless, ok_pattern, unheard};
use crate::syntax::{Function, Loose, Parsed, constant, functions, line, loose};

pub const UNBOUND_WAIT: &str = "waits without a deadline: use the form with a timeout";
pub const SWALLOWED: &str = "turns an error into nothing: pass it on with its cause";
pub const TEARDOWN: &str = "turns an error into nothing where a drop cannot pass it on: let a close of the type pass \
                            it on, and the reviewer lists the drop with its reason in xtask/src/allowed.rs";
pub const UNNEEDED: &str = "is listed in xtask/src/allowed.rs and nothing there needs it: remove the entry";
const DROP: &str = "::drop";
pub const OR_LISTED: &str = "or the reviewer lists the place with its reason in xtask/src/allowed.rs";
const WAITING: &[&str] = &["wait", "wait_while"];
const WAITING_BARE: &[&str] = &["recv", "join", "accept", "incoming", "output", "wait_with_output"];
const HANDING: &str = "send";
const RUNNING: &str = "status";
const DRAINING: &[&str] = &["iter", "into_iter"];
const PARKING: &[&str] = &["thread", "park"];
const JOINED_PLACES: &[&str] = &["Path", "PathBuf"];
const PROCESS_COMMAND: &str = "std::process::Command";
const TIMING: &[&str] = &["timeout", "timeout_at"];
const AWAITED: &[&str] = &[
    "acquire",
    "acquire_many",
    "acquire_owned",
    "changed",
    "join_next",
    "notified",
    "spawn",
    "spawn_blocking",
    "wait_for",
];
const SPAWNING: &[&str] = &["spawn", "spawn_blocking", "spawn_local"];
const RECEIVER_KIND: &str = "Receiver";
const COMMAND_KIND: &str = "Command";
const STREAMS: &[&str] = &["TcpStream", "UnixStream"];
const FALLING_BACK: &[&str] = &["unwrap_or", "unwrap_or_default", "map_or"];
const RECOVERING: &[&str] = &["or_else", "map_or_else"];
const EMPTYING: &[&str] = &["ok", "unwrap_or", "unwrap_or_default"];

struct Found {
    kind: String,
    line: usize,
    said: &'static str,
}

struct Around<'r> {
    resolver: Resolver<'r>,
    fallible: &'r Fallible,
    receivers: Receivers,
    commands: bool,
}

struct Hazards<'r> {
    around: &'r Around<'r>,
    found: Vec<Found>,
    timed: usize,
    bounded: bool,
    raising: bool,
}

fn waiting(name: &str) -> bool {
    WAITING.contains(&name) || WAITING_BARE.contains(&name) || name == HANDING
}

fn takes_every_error(pattern: &Pat) -> bool {
    if let Pat::Paren(inner) = pattern {
        return takes_every_error(&inner.pat);
    }
    let Pat::TupleStruct(shape) = pattern else { return false };
    let called = |name: &str| shape.path.segments.last().is_some_and(|last| last.ident == name);
    if called("Err") {
        return matches!(shape.elems.first(), Some(Pat::Ident(named)) if named.subpat.is_none() && !constant(named))
            && !nameless(&shape.elems);
    }
    called("Some") && shape.elems.first().is_some_and(takes_every_error)
}

fn passes_on(arm: &Arm) -> bool {
    takes_every_error(&arm.pat)
}

fn ends_raising(last: &Stmt) -> bool {
    let Stmt::Expr(value, ended) = last else { return false };
    (ended.is_none() || matches!(value, Expr::Return(_) | Expr::Try(_))) && raises(value)
}

fn raises(value: &Expr) -> bool {
    if let Expr::Block(held) = value {
        return held.block.stmts.last().is_some_and(ends_raising);
    }
    if let Expr::Return(left) = value {
        return left.expr.as_deref().is_some_and(raises);
    }
    if let Expr::Try(tried) = value {
        return raises(&tried.expr);
    }
    let Expr::Call(call) = value else { return false };
    matches!(call.func.as_ref(), Expr::Path(named) if named.path.segments.last().is_some_and(|last| last.ident == "Err"))
}

fn held(base: &Expr) -> bool {
    if let Expr::Paren(inner) = base {
        return held(&inner.expr);
    }
    if let Expr::Reference(borrowed) = base {
        return held(&borrowed.expr);
    }
    if let Expr::MethodCall(call) = base {
        return AWAITED.contains(&call.method.to_string().as_str());
    }
    if let Expr::Call(call) = base {
        let made = |named: &ExprPath| named.path.segments.last().map(|last| last.ident.to_string());
        return matches!(call.func.as_ref(), Expr::Path(named) if made(named).is_some_and(|name| SPAWNING.contains(&name.as_str())));
    }
    matches!(base, Expr::Path(_) | Expr::Field(_))
}

impl Hazards<'_> {
    fn note(&mut self, kind: &str, at: usize, said: &'static str) {
        self.found.push(Found { kind: kind.to_owned(), line: at, said });
    }

    fn judge_call(&mut self, names: &[&str], call: &ExprCall, at: usize) {
        if matches!(names, ["drop"] | ["std", "mem", "drop"]) && call.args.first().is_some_and(fresh) {
            self.note("drop", at, SWALLOWED);
        }
        if let [.., before, last] = names
            && *last == "connect"
            && STREAMS.contains(before)
        {
            self.note(last, at, UNBOUND_WAIT);
        }
    }

    fn judge_value(&mut self, names: &[&str], at: usize) {
        let [.., owner, last] = names else { return };
        let typed = owner.starts_with(char::is_uppercase) && !JOINED_PLACES.contains(owner);
        let drains = *owner == RECEIVER_KIND && DRAINING.contains(last);
        if (typed && waiting(last))
            || drains
            || [PARKING, &[COMMAND_KIND, RUNNING]].contains(&[*owner, *last].as_slice())
        {
            self.note(last, at, UNBOUND_WAIT);
        }
        if *owner == "Result" && EMPTYING.contains(last) {
            self.note(last, at, SWALLOWED);
        }
    }

    fn waits(&self, name: &str, call: &ExprMethodCall) -> bool {
        if !call.args.is_empty() {
            return WAITING.contains(&name) || (name == HANDING && call.args.len() == 1);
        }
        let drains = DRAINING.contains(&name) && self.around.receivers.holds(&call.receiver);
        let runs = name == RUNNING && self.around.commands;
        WAITING.contains(&name) || WAITING_BARE.contains(&name) || drains || runs
    }

    fn swallows(&self, name: &str, call: &ExprMethodCall) -> bool {
        let ignoring = call.args.first().is_some_and(ignores_error);
        if name == "ok" || name == "unwrap_or_else" {
            let lost = call.args.is_empty() && !Fallible::conversion(&call.receiver);
            return if name == "ok" { lost } else { ignoring };
        }
        let recovers = RECOVERING.contains(&name) && ignoring;
        let falls = FALLING_BACK.contains(&name) && self.around.fallible.fails(&call.receiver);
        (recovers || falls) && !Fallible::converts(&call.receiver)
    }
}

impl<'a> Visit<'a> for Hazards<'_> {
    fn visit_item_fn(&mut self, _nested: &'a ItemFn) {}

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }

    fn visit_block(&mut self, block: &'a Block) {
        for passed in unheard(block, self.around.fallible) {
            self.note(passed.kind, passed.line, SWALLOWED);
        }
        visit::visit_block(self, block);
    }

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        let name = call.method.to_string();
        let at = line(call.method.span());
        if !std::mem::take(&mut self.bounded) && self.waits(&name, call) {
            self.note(&name, at, UNBOUND_WAIT);
        }
        if self.swallows(&name, call) {
            self.note(&name, at, SWALLOWED);
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'a ExprCall) {
        let bounded = std::mem::take(&mut self.bounded);
        let timing = if let Expr::Path(named) = call.func.as_ref() {
            let at = path_line(&named.path);
            for resolved in self.around.resolver.resolved(&named.path).iter().filter(|_| !bounded) {
                self.judge_call(&resolved.split("::").collect::<Vec<_>>(), call, at);
            }
            named.path.segments.last().is_some_and(|last| TIMING.contains(&last.ident.to_string().as_str()))
        } else {
            false
        };
        self.timed = self.timed.saturating_add(usize::from(timing));
        self.visit_expr(&call.func);
        for argument in &call.args {
            self.bounded = timing && matches!(argument, Expr::MethodCall(_) | Expr::Call(_));
            self.visit_expr(argument);
        }
        self.timed = self.timed.saturating_sub(usize::from(timing));
    }

    fn visit_expr_await(&mut self, awaited: &'a ExprAwait) {
        if held(&awaited.base) && self.timed == 0 {
            self.note("await", line(awaited.await_token.span), UNBOUND_WAIT);
        }
        self.bounded = self.timed > 0 && matches!(awaited.base.as_ref(), Expr::MethodCall(_) | Expr::Call(_));
        visit::visit_expr_await(self, awaited);
    }

    fn visit_expr_assign(&mut self, assigned: &'a ExprAssign) {
        if matches!(assigned.left.as_ref(), Expr::Infer(_)) && self.around.fallible.fails(&assigned.right) {
            self.note("_ =", line(assigned.eq_token.span), SWALLOWED);
        }
        if let Some(lost) = emptied(&assigned.right).filter(|_| matches!(assigned.left.as_ref(), Expr::Infer(_))) {
            self.note(lost.kind, lost.line, SWALLOWED);
        }
        visit::visit_expr_assign(self, assigned);
    }

    fn visit_expr_match(&mut self, matched: &'a ExprMatch) {
        let other = matched.arms.iter().find(|arm| nameless([&arm.pat]) && !raises(&arm.body));
        let loses = matched.arms.iter().any(|arm| ok_pattern(&arm.pat)) && !matched.arms.iter().any(passes_on);
        if let Some(other) = other.filter(|_| loses) {
            self.note("_ =>", line(other.fat_arrow_token.spans[0]), SWALLOWED);
        }
        visit::visit_expr_match(self, matched);
    }

    fn visit_expr_path(&mut self, named: &'a ExprPath) {
        for resolved in self.around.resolver.resolved(&named.path) {
            self.judge_value(&resolved.split("::").collect::<Vec<_>>(), path_line(&named.path));
        }
        visit::visit_expr_path(self, named);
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

    fn visit_expr_while(&mut self, repeated: &'a ExprWhile) {
        if bindings(&repeated.cond).into_iter().any(ok_pattern) {
            self.note("while let Ok", line(repeated.while_token.span), SWALLOWED);
        }
        visit::visit_expr_while(self, repeated);
    }

    fn visit_expr_for_loop(&mut self, repeated: &'a ExprForLoop) {
        if self.around.receivers.holds(&repeated.expr) {
            self.note("for", line(repeated.for_token.span), UNBOUND_WAIT);
        }
        visit::visit_expr_for_loop(self, repeated);
    }

    fn visit_arm(&mut self, arm: &'a Arm) {
        let before = std::mem::replace(&mut self.raising, raises(&arm.body));
        self.visit_pat(&arm.pat);
        self.raising = before;
        self.visit_expr(&arm.body);
    }

    fn visit_pat_tuple_struct(&mut self, pattern: &'a PatTupleStruct) {
        let erring = pattern.path.segments.last().is_some_and(|last| last.ident == "Err");
        if erring && nameless(&pattern.elems) && !self.raising {
            self.note("Err(_)", path_line(&pattern.path), SWALLOWED);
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

fn function_faults(function: &Function<'_>, around: &Around<'_>, leave: &mut Leave<'_>) -> Vec<String> {
    let Some(block) = function.block else { return Vec::new() };
    let mut hazards = Hazards { around, found: Vec::new(), timed: 0, bounded: false, raising: false };
    hazards.visit_block(block);
    told(&Spot { path: function.path, titled: function.titled() }, hazards.found, leave)
}

fn loose_faults(path: &str, held: Loose<'_>, around: &Around<'_>, leave: &mut Leave<'_>) -> Vec<String> {
    let mut hazards = Hazards { around, found: Vec::new(), timed: 0, bounded: false, raising: false };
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
    let fallible = Fallible::of(&parsed.iter().filter(product).collect::<Vec<_>>());
    let mut leave = Leave { allowed, needed: vec![false; allowed.len()] };
    let mut found = Vec::new();
    for tree in parsed.iter().filter(product) {
        let runs = tree.source.lines.iter().any(|line| line.contains(RUNNING));
        let around = Around {
            resolver: Resolver::of(tree, &renames),
            fallible: &fallible,
            receivers: Receivers::of(&tree.file),
            commands: runs
                && references(tree, &renames).iter().any(|reference| reference.path.starts_with(PROCESS_COMMAND)),
        };
        for function in functions(tree) {
            found.extend(function_faults(&function, &around, &mut leave));
        }
        for held in loose(tree) {
            found.extend(loose_faults(&tree.source.path, held, &around, &mut leave));
        }
    }
    found.extend(leave.unneeded(parsed));
    found
}
