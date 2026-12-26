use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{
    Expr, Field, GenericArgument, Ident, ItemType, Local, Macro, Member, Pat, PatType, PathArguments, Type, UseRename,
};

use crate::macros::walk;

const RECEIVER: &str = "Receiver";
const CHANNELS: &[&str] = &["channel", "sync_channel"];
const WRAPPING: &[&str] = &["Option", "Box", "Arc", "Rc", "Mutex", "RefCell"];
const MOST_ALIASES: usize = 64;

fn holds(kind: &Type, kinds: &BTreeSet<String>) -> bool {
    if let Type::Reference(borrowed) = kind {
        return holds(&borrowed.elem, kinds);
    }
    let Type::Path(named) = kind else { return false };
    let Some(last) = named.path.segments.last() else { return false };
    let name = last.ident.to_string();
    let PathArguments::AngleBracketed(given) = &last.arguments else {
        return name == RECEIVER || kinds.contains(&name);
    };
    let inner =
        given.args.iter().find_map(|one| if let GenericArgument::Type(inner) = one { Some(inner) } else { None });
    name == RECEIVER
        || kinds.contains(&name)
        || (WRAPPING.contains(&name.as_str()) && inner.is_some_and(|inner| holds(inner, kinds)))
}

#[derive(Default)]
struct KindAliases {
    kinds: BTreeSet<String>,
}

impl<'a> Visit<'a> for KindAliases {
    fn visit_item_type(&mut self, item: &'a ItemType) {
        if holds(&item.ty, &self.kinds) {
            self.kinds.insert(item.ident.to_string());
        }
    }

    fn visit_use_rename(&mut self, renamed: &'a UseRename) {
        if renamed.ident == RECEIVER || self.kinds.contains(&renamed.ident.to_string()) {
            self.kinds.insert(renamed.rename.to_string());
        }
    }
}

#[derive(Default)]
pub struct Receivers {
    names: BTreeSet<String>,
    kinds: BTreeSet<String>,
}

impl Receivers {
    #[must_use]
    pub fn of(file: &syn::File) -> Self {
        let mut renamed = KindAliases::default();
        for _ in 0..MOST_ALIASES {
            let before = renamed.kinds.len();
            renamed.visit_file(file);
            if renamed.kinds.len() == before {
                break;
            }
        }
        let mut receivers = Self { names: BTreeSet::new(), kinds: renamed.kinds };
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
            && holds(&typed.ty, &self.kinds)
        {
            self.keep(&named.ident);
        }
        visit::visit_pat_type(self, typed);
    }

    fn visit_field(&mut self, field: &'a Field) {
        if let Some(name) = field.ident.as_ref().filter(|_| holds(&field.ty, &self.kinds)) {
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
