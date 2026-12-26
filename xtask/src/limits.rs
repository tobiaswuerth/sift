use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{BinOp, Block, ExprBinary, ExprField, ExprMethodCall, ExprPath, Macro, Member};

use crate::macros::walk;

const LIMITING: &[&str] =
    &["checked_sub", "chunks", "clamp", "drain", "min", "saturating_sub", "split_off", "take", "truncate"];

#[derive(Default)]
pub struct Limits {
    fields: BTreeSet<String>,
    names: BTreeSet<String>,
    limiting: usize,
}

impl Limits {
    #[must_use]
    pub fn of(block: &Block) -> Self {
        let mut limits = Self::default();
        limits.visit_block(block);
        limits
    }

    #[must_use]
    pub const fn fields(&self) -> &BTreeSet<String> {
        &self.fields
    }

    #[must_use]
    pub const fn names(&self) -> &BTreeSet<String> {
        &self.names
    }

    fn enter(&mut self, limits: usize, inside: impl FnOnce(&mut Self)) {
        let before = self.limiting;
        self.limiting = before.saturating_add(limits);
        inside(self);
        self.limiting = before;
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
        let limiting = LIMITING.contains(&call.method.to_string().as_str());
        self.enter(usize::from(limiting), |inside| visit::visit_expr_method_call(inside, call));
    }

    fn visit_expr_field(&mut self, field: &'a ExprField) {
        if let Member::Named(name) = &field.member {
            self.fields.insert(name.to_string());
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
