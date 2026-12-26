use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{BinOp, Block, Expr, ExprBinary, ExprField, ExprMethodCall, ExprPath, Macro, Member};

use crate::macros::{seen, walk};

pub const LOCAL: &str = ".";
pub const OWN_FIELD: &str = "self.";
const OWNER: &str = "self";
const READING_CUTS: &[&str] = &["chunks", "take"];
const LIMITING: &[&str] =
    &["checked_sub", "chunks", "clamp", "drain", "min", "saturating_sub", "split_off", "take", "truncate"];

#[derive(Default)]
pub struct Limits {
    fields: BTreeSet<String>,
    names: BTreeSet<String>,
    limiting: usize,
    tied: BTreeSet<Tie>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tie {
    pub field: String,
    pub name: String,
}

impl Limits {
    #[must_use]
    pub fn of(block: &Block) -> Self {
        seen(|limits: &mut Self| limits.visit_block(block))
    }

    #[must_use]
    pub const fn tied(&self) -> &BTreeSet<Tie> {
        &self.tied
    }

    fn tie(&mut self) {
        let (fields, names) = (std::mem::take(&mut self.fields), std::mem::take(&mut self.names));
        let locals = names.iter().map(|name| format!("{LOCAL}{name}"));
        for field in fields.into_iter().chain(locals) {
            self.tied.extend(names.iter().map(|name| Tie { field: field.clone(), name: name.clone() }));
        }
    }

    fn enter(&mut self, limits: usize, inside: impl FnOnce(&mut Self)) {
        let before = self.limiting;
        self.limiting = before.saturating_add(limits);
        inside(self);
        self.limiting = before;
        if before == 0 && limits > 0 {
            self.tie();
        }
    }
}

const fn compares(operator: &BinOp) -> bool {
    matches!(operator, BinOp::Lt(_) | BinOp::Le(_) | BinOp::Gt(_) | BinOp::Ge(_) | BinOp::Eq(_) | BinOp::Ne(_))
}

impl<'a> Visit<'a> for Limits {
    fn visit_expr_binary(&mut self, binary: &'a ExprBinary) {
        self.enter(usize::from(compares(&binary.op)), |inside| visit::visit_expr_binary(inside, binary));
    }

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        let name = call.method.to_string();
        if READING_CUTS.contains(&name.as_str()) {
            self.visit_expr(&call.receiver);
            return self.enter(1, |inside| call.args.iter().for_each(|argument| inside.visit_expr(argument)));
        }
        let limiting = LIMITING.contains(&name.as_str());
        self.enter(usize::from(limiting), |inside| visit::visit_expr_method_call(inside, call));
    }

    fn visit_expr_field(&mut self, field: &'a ExprField) {
        let name = match &field.member {
            Member::Named(name) => name.to_string(),
            Member::Unnamed(place) => place.index.to_string(),
        };
        let own = matches!(field.base.as_ref(), Expr::Path(owner) if owner.path.is_ident(OWNER));
        if self.limiting > 0 {
            self.fields.insert(if own { format!("{OWN_FIELD}{name}") } else { name });
        }
        visit::visit_expr_field(self, field);
    }

    fn visit_expr_path(&mut self, path: &'a ExprPath) {
        if let Some(last) = path.path.segments.last().filter(|_| self.limiting > 0) {
            self.names.insert(last.ident.to_string());
        }
        visit::visit_expr_path(self, path);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}
