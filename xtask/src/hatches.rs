use syn::visit::{self, Visit};
use syn::{
    Attribute, ExprUnsafe, ItemExternCrate, ItemForeignMod, ItemImpl, ItemMod, ItemTrait, Meta, Safety, Signature,
};

pub use crate::concealed::{CLOSED, CONCEALED, CONDITION, RAW, UNSAFE};

use crate::concealed::{START, Said, concealed, platform};
use crate::imports::Renames;
use crate::sources::Source;
use crate::syntax::{Parsed, Platform, functions, line};

pub const HATCH: &str = "a check is met, not switched off: ask the owner where one is truly wrong";
pub const TESTS_ONLY: &str = "a test lives under tests/";
pub const DOCUMENTED: &str = "the sources hold no comments, doc attributes included: let the code speak";
pub const STACKED: &str = "two conditions on one item, or one inside another, compile it nowhere or say the same \
                           twice: keep one cfg";
pub const EXTERN: &str = "an `extern crate` line gives a library a name that no check follows: import it with `use`";
const PERMITTED: &[&str] = &[
    "derive",
    "must_use",
    "inline",
    "repr",
    "non_exhaustive",
    "global_allocator",
    "default",
    "arg",
    "command",
    "serde",
];

struct Hatches<'s> {
    source: &'s Source,
    conditions: usize,
    found: Vec<Said>,
}

impl Hatches<'_> {
    fn note(&mut self, at: usize, what: &str, said: &str) {
        self.found.push(Said::at(self.source, at, what, said));
    }

    fn commented(&self, at: usize) -> bool {
        let text = self.source.lines.get(at.saturating_sub(1)).map_or("", |text| text.trim_start());
        text.starts_with("///") || text.starts_with("//!")
    }

    fn refusal(&self, name: &str, attribute: &Attribute, at: usize) -> Option<&'static str> {
        match name {
            "doc" => (!self.commented(at)).then_some(DOCUMENTED),
            "cfg" => match &attribute.meta {
                Meta::List(list) if platform(&list.tokens) => None,
                Meta::Path(_) | Meta::List(_) | Meta::NameValue(_) => Some(CONDITION),
            },
            "test" => (!self.source.test()).then_some(TESTS_ONLY),
            "expect" => (self.source.path != START).then_some(HATCH),
            kept if PERMITTED.contains(&kept) => None,
            _ => Some(HATCH),
        }
    }

    fn refuse_unsafe(&mut self, at: usize) {
        if self.source.path != START {
            self.note(at, "unsafe", UNSAFE);
        }
    }

    fn enter(&mut self, attributes: &[Attribute], at: usize, name: &str, inside: impl FnOnce(&mut Self)) {
        let (above, own) = (self.conditions, conditions(attributes));
        self.conditions = above.saturating_add(own);
        if own > 0 && self.conditions > 1 {
            self.note(at, name, STACKED);
        }
        inside(self);
        self.conditions = above;
    }
}

fn conditions(attributes: &[Attribute]) -> usize {
    attributes.iter().filter(|attribute| attribute.path().is_ident("cfg")).count()
}

impl<'a> Visit<'a> for Hatches<'_> {
    fn visit_attribute(&mut self, attribute: &'a Attribute) {
        let segments: Vec<String> = attribute.path().segments.iter().map(|segment| segment.ident.to_string()).collect();
        let name = segments.join("::");
        let at = line(attribute.pound_token.span);
        if let Some(said) = self.refusal(&name, attribute, at) {
            self.note(at, &format!("#[{name}]"), said);
        }
        visit::visit_attribute(self, attribute);
    }

    fn visit_expr_unsafe(&mut self, block: &'a ExprUnsafe) {
        self.refuse_unsafe(line(block.unsafe_token.span));
        visit::visit_expr_unsafe(self, block);
    }

    fn visit_signature(&mut self, signature: &'a Signature) {
        if let Safety::Unsafe(token) = &signature.safety {
            self.refuse_unsafe(line(token.span));
        }
        visit::visit_signature(self, signature);
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        if let Some(token) = &item.unsafety {
            self.refuse_unsafe(line(token.span));
        }
        let at = line(item.impl_token.span);
        self.enter(&item.attrs, at, "impl", |inside| visit::visit_item_impl(inside, item));
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        if let Some(token) = &item.unsafety {
            self.refuse_unsafe(line(token.span));
        }
        let at = line(item.ident.span());
        self.enter(&item.attrs, at, &item.ident.to_string(), |inside| visit::visit_item_trait(inside, item));
    }

    fn visit_item_foreign_mod(&mut self, item: &'a ItemForeignMod) {
        self.refuse_unsafe(line(item.abi.extern_token.span));
        visit::visit_item_foreign_mod(self, item);
    }

    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        let at = line(item.ident.span());
        self.enter(&item.attrs, at, &item.ident.to_string(), |inside| visit::visit_item_mod(inside, item));
    }

    fn visit_item_extern_crate(&mut self, item: &'a ItemExternCrate) {
        self.note(line(item.extern_token.span), "extern crate", EXTERN);
    }
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let renames = Renames::of(parsed);
    let mut found = Vec::new();
    for tree in parsed {
        let mut hatches = Hatches { source: tree.source, conditions: 0, found: Vec::new() };
        hatches.visit_file(&tree.file);
        hatches.found.append(&mut concealed(tree, &renames));
        for function in functions(tree) {
            let above = usize::from(function.context != Platform::Any);
            let own = conditions(function.attributes);
            if own > 0 && above.saturating_add(own) > 1 {
                hatches.note(function.line(), &function.titled(), STACKED);
            }
        }
        hatches.found.sort_by_key(|said| said.line);
        found.extend(hatches.found.into_iter().map(|said| said.text));
    }
    found
}
