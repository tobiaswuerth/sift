use std::collections::{BTreeMap, BTreeSet};

use syn::visit::Visit;
use syn::{Block, Expr, ExprCall, ItemType, ReturnType, Signature, Stmt, Type};

use crate::syntax::{Parsed, functions};

pub const RESULT: &str = "Result";
const STANDARD: &[&str] = &[
    "copy",
    "create_dir",
    "create_dir_all",
    "flush",
    "kill",
    "parse",
    "read_exact",
    "read_line",
    "read_to_end",
    "read_to_string",
    "remove_dir",
    "remove_dir_all",
    "remove_file",
    "rename",
    "send",
    "set_len",
    "set_modified",
    "set_permissions",
    "sync_all",
    "sync_data",
    "try_from",
    "try_into",
    "try_send",
    "try_wait",
    "write_all",
    "write_fmt",
];
const ENDING_VERBS: &[&str] = &["close", "discard", "finish", "leave", "publish", "seal", "settle", "stop"];
const INNOCENT: &[&str] = &[
    "all", "any", "append", "chain", "clear", "collect", "count", "entry", "filter", "find", "first", "fold", "front",
    "get", "insert", "join", "last", "lines", "new", "next", "peek", "position", "push", "remove", "skip", "sort",
    "split", "take",
];
const CONVERTING: &[&str] = &["parse", "try_from", "try_into"];
const PASSING: &[&str] = &["and", "and_then", "inspect", "inspect_err", "map", "map_err", "or", "or_else"];
const PRINTING: &[&str] = &["write", "writeln"];

#[derive(Default)]
struct Results {
    names: BTreeSet<String>,
}

impl Results {
    fn holds(&self, kind: &Type) -> bool {
        let Type::Path(path) = kind else { return false };
        path.path.segments.last().is_some_and(|last| self.names.contains(&last.ident.to_string()))
    }

    fn returned(&self, signature: &Signature) -> bool {
        matches!(&signature.output, ReturnType::Type(_, kind) if self.holds(kind))
    }
}

impl<'a> Visit<'a> for Results {
    fn visit_item_type(&mut self, item: &'a ItemType) {
        if self.holds(&item.ty) {
            self.names.insert(item.ident.to_string());
        }
    }
}

pub struct Fallible {
    names: BTreeSet<String>,
}

impl Fallible {
    #[must_use]
    pub fn of(parsed: &[&Parsed<'_>]) -> Self {
        let mut results = Results { names: BTreeSet::from([RESULT.to_owned()]) };
        let mut known = 0;
        while known < results.names.len() {
            known = results.names.len();
            for tree in parsed {
                results.visit_file(&tree.file);
            }
        }
        let mut defined: BTreeMap<String, bool> = BTreeMap::new();
        for function in parsed.iter().flat_map(|tree| functions(tree)) {
            let fails = results.returned(function.signature);
            let name = function.name();
            let one = ENDING_VERBS.contains(&name.as_str());
            defined
                .entry(name)
                .and_modify(|held| *held = if one { *held || fails } else { *held && fails })
                .or_insert(fails);
        }
        let own = defined.into_iter().filter(|(_, fails)| *fails).map(|(name, _)| name);
        Self { names: STANDARD.iter().map(|name| (*name).to_owned()).chain(own).collect() }
    }

    #[must_use]
    pub fn conversion(value: &Expr) -> bool {
        let converting = |name: String| CONVERTING.contains(&name.as_str());
        if let Expr::MethodCall(call) = value {
            return converting(call.method.to_string());
        }
        matches!(value, Expr::Call(call) if called(call).is_some_and(converting))
    }

    #[must_use]
    pub fn converts(value: &Expr) -> bool {
        if let Expr::MethodCall(call) = value
            && PASSING.contains(&call.method.to_string().as_str())
        {
            return Self::converts(&call.receiver);
        }
        Self::conversion(value)
    }

    fn ends(&self, block: &Block) -> bool {
        matches!(block.stmts.last(), Some(Stmt::Expr(last, None)) if self.fails(last))
    }

    fn chooses(&self, value: &Expr) -> bool {
        if let Expr::If(branch) = value {
            let other = branch.else_branch.as_ref().is_some_and(|other| self.fails(&other.1));
            return other || self.ends(&branch.then_branch);
        }
        if let Expr::Match(matched) = value {
            return matched.arms.iter().any(|arm| self.fails(&arm.body));
        }
        matches!(value, Expr::Block(block) if self.ends(&block.block))
    }

    #[must_use]
    pub fn fails(&self, value: &Expr) -> bool {
        if let Expr::MethodCall(call) = value {
            let name = call.method.to_string();
            if PASSING.contains(&name.as_str()) {
                return self.fails(&call.receiver);
            }
            return self.names.contains(&name) && !INNOCENT.contains(&name.as_str());
        }
        if let Expr::Await(awaited) = value {
            return self.fails(&awaited.base);
        }
        if let Expr::Paren(inner) = value {
            return self.fails(&inner.expr);
        }
        let failing = matches!(value, Expr::Call(call) if called(call).is_some_and(|name| self.names.contains(&name)));
        failing || writes(value) || self.chooses(value)
    }
}

fn called(call: &ExprCall) -> Option<String> {
    let Expr::Path(named) = call.func.as_ref() else { return None };
    named.path.segments.last().map(|last| last.ident.to_string())
}

#[must_use]
pub fn writes(value: &Expr) -> bool {
    matches!(value, Expr::Macro(called) if PRINTING.iter().any(|name| called.mac.path.is_ident(name)))
}
