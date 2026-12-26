use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{Expr, Field, Ident, Local, Macro, Member, Pat, PatType, Type, TypePath};

use crate::macros::walk;

const RECEIVER: &str = "Receiver";
const CHANNELS: &[&str] = &["channel", "sync_channel"];

#[derive(Default)]
struct Holds {
    receiver: bool,
}

impl<'a> Visit<'a> for Holds {
    fn visit_type_path(&mut self, path: &'a TypePath) {
        self.receiver |= path.path.segments.last().is_some_and(|last| last.ident == RECEIVER);
        visit::visit_type_path(self, path);
    }
}

fn holds(kind: &Type) -> bool {
    let mut holds = Holds::default();
    holds.visit_type(kind);
    holds.receiver
}

#[derive(Default)]
pub struct Receivers {
    names: BTreeSet<String>,
}

impl Receivers {
    #[must_use]
    pub fn of(file: &syn::File) -> Self {
        let mut receivers = Self::default();
        receivers.visit_file(file);
        receivers
    }

    fn keep(&mut self, name: &Ident) {
        self.names.insert(name.to_string());
    }

    #[must_use]
    pub fn holds(&self, value: &Expr) -> bool {
        if let Expr::Reference(borrowed) = value {
            return self.holds(&borrowed.expr);
        }
        if let Expr::Paren(inner) = value {
            return self.holds(&inner.expr);
        }
        if let Expr::Field(field) = value {
            return matches!(&field.member, Member::Named(name) if self.names.contains(&name.to_string()));
        }
        let Expr::Path(named) = value else { return false };
        named.path.get_ident().is_some_and(|name| self.names.contains(&name.to_string()))
    }
}

impl<'a> Visit<'a> for Receivers {
    fn visit_pat_type(&mut self, typed: &'a PatType) {
        if let Pat::Ident(named) = typed.pat.as_ref()
            && holds(&typed.ty)
        {
            self.keep(&named.ident);
        }
        visit::visit_pat_type(self, typed);
    }

    fn visit_field(&mut self, field: &'a Field) {
        if let Some(name) = field.ident.as_ref().filter(|_| holds(&field.ty)) {
            self.keep(name);
        }
        visit::visit_field(self, field);
    }

    fn visit_local(&mut self, local: &'a Local) {
        if let (Pat::Tuple(pair), Some(init)) = (&local.pat, &local.init)
            && let Expr::Call(call) = init.expr.as_ref()
            && let Expr::Path(made) = call.func.as_ref()
            && made.path.segments.last().is_some_and(|last| CHANNELS.contains(&last.ident.to_string().as_str()))
            && let Some(Pat::Ident(taking)) = pair.elems.last()
        {
            self.keep(&taking.ident);
        }
        visit::visit_local(self, local);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}
