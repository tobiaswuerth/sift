use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Arm, Attribute, Expr, ExprUnsafe, Field, FieldValue, ImplItem, ImplItemFn, Item, ItemExternCrate, ItemFn,
    ItemForeignMod, ItemImpl, ItemMod, ItemTrait, Meta, Safety, Signature, Stmt, Token, TraitItem, TraitItemFn,
    Variant,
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
pub const DERIVED: &str = "a derive is written by its name alone and imported with `use`, so that the bans see its \
                           library";
pub const COMPUTED: &str = "an attribute holds names and plain values, and a closure, a call or a block there is read \
                            by no check: name a function instead";
const DERIVE: &str = "derive";
const ITEM: &str = "an item";
const STATEMENT: &str = "a statement";
const PART: &str = "a field, a variant or an arm";
const VALUED: &[&str] = &["arg", "command"];
const VALUE_PARSER: &str = "value_parser";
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

fn plain(value: &Expr) -> bool {
    if let Expr::Array(array) = value {
        return array.elems.iter().all(plain);
    }
    if let Expr::Range(range) = value {
        return [&range.start, &range.end].into_iter().flatten().all(|end| plain(end));
    }
    if let Expr::MethodCall(call) = value {
        return parses(&call.receiver) && call.args.iter().all(plain);
    }
    if parses(value) {
        return true;
    }
    if let Expr::Unary(signed) = value {
        return plain(&signed.expr);
    }
    matches!(value, Expr::Lit(_) | Expr::Path(_))
}

fn parses(value: &Expr) -> bool {
    if let Expr::MethodCall(call) = value {
        return parses(&call.receiver) && call.args.iter().all(plain);
    }
    matches!(value, Expr::Macro(called) if called.mac.path.segments.last().is_some_and(|last| last.ident == VALUE_PARSER))
}

fn computed(attribute: &Attribute) -> bool {
    let Ok(held) = attribute.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else { return true };
    held.iter().any(|meta| match meta {
        Meta::Path(_) => false,
        Meta::NameValue(named) => !plain(&named.value),
        Meta::List(_) => true,
    })
}

fn inside(name: &str, attribute: &Attribute) -> Option<&'static str> {
    let Meta::List(list) = &attribute.meta else { return None };
    if name == DERIVE {
        return list.tokens.to_string().contains("::").then_some(DERIVED);
    }
    (VALUED.contains(&name) && computed(attribute)).then_some(COMPUTED)
}

struct Hatches<'s> {
    source: &'s Source,
    conditions: usize,
    bodies: usize,
    found: Vec<Said>,
}

fn leading(tokens: TokenStream) -> usize {
    let mut found = 0_usize;
    let mut tokens = tokens.into_iter();
    while let (Some(TokenTree::Punct(mark)), Some(TokenTree::Group(held))) = (tokens.next(), tokens.next()) {
        let conditional = matches!(held.stream().into_iter().next(), Some(TokenTree::Ident(name)) if name == "cfg");
        found = found.saturating_add(usize::from(mark.as_char() == '#' && conditional));
    }
    found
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
            kept if PERMITTED.contains(&kept) => inside(kept, attribute),
            _ => Some(HATCH),
        }
    }

    fn refuse_unsafe(&mut self, at: usize) {
        if self.source.path != START {
            self.note(at, "unsafe", UNSAFE);
        }
    }

    fn enter(&mut self, attributes: &[Attribute], at: usize, name: &str, inside: impl FnOnce(&mut Self)) {
        self.nest(conditions(attributes), at, name, inside);
    }

    fn nest(&mut self, own: usize, at: usize, name: &str, inside: impl FnOnce(&mut Self)) {
        let above = self.conditions;
        self.conditions = above.saturating_add(own);
        if own > 0 && self.conditions > 1 {
            self.note(at, name, STACKED);
        }
        inside(self);
        self.conditions = above;
    }

    fn body(&mut self, attributes: &[Attribute], signature: &Signature, inside: impl FnOnce(&mut Self)) {
        let (above, own) = (self.conditions, conditions(attributes));
        self.conditions = above.saturating_add(own);
        if self.bodies > 0 && own > 0 && self.conditions > 1 {
            self.note(line(signature.ident.span()), &signature.ident.to_string(), STACKED);
        }
        self.bodies = self.bodies.saturating_add(1);
        inside(self);
        self.bodies = self.bodies.saturating_sub(1);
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

    fn visit_item(&mut self, item: &'a Item) {
        if matches!(item, Item::Impl(_) | Item::Trait(_) | Item::Mod(_) | Item::Fn(_)) {
            return visit::visit_item(self, item);
        }
        let own = leading(item.to_token_stream());
        self.nest(own, line(item.span()), ITEM, |inside| visit::visit_item(inside, item));
    }

    fn visit_impl_item(&mut self, item: &'a ImplItem) {
        let own = if matches!(item, ImplItem::Fn(_)) { 0 } else { leading(item.to_token_stream()) };
        self.nest(own, line(item.span()), ITEM, |inside| visit::visit_impl_item(inside, item));
    }

    fn visit_trait_item(&mut self, item: &'a TraitItem) {
        let own = if matches!(item, TraitItem::Fn(_)) { 0 } else { leading(item.to_token_stream()) };
        self.nest(own, line(item.span()), ITEM, |inside| visit::visit_trait_item(inside, item));
    }

    fn visit_stmt(&mut self, statement: &'a Stmt) {
        let own = if matches!(statement, Stmt::Item(_)) { 0 } else { leading(statement.to_token_stream()) };
        self.nest(own, line(statement.span()), STATEMENT, |inside| visit::visit_stmt(inside, statement));
    }

    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.body(&item.attrs, &item.sig, |inside| visit::visit_item_fn(inside, item));
    }

    fn visit_impl_item_fn(&mut self, item: &'a ImplItemFn) {
        self.body(&item.attrs, &item.sig, |inside| visit::visit_impl_item_fn(inside, item));
    }

    fn visit_trait_item_fn(&mut self, item: &'a TraitItemFn) {
        self.body(&item.attrs, &item.sig, |inside| visit::visit_trait_item_fn(inside, item));
    }

    fn visit_field(&mut self, field: &'a Field) {
        self.enter(&field.attrs, line(field.span()), PART, |inside| visit::visit_field(inside, field));
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.enter(&variant.attrs, line(variant.span()), PART, |inside| visit::visit_variant(inside, variant));
    }

    fn visit_arm(&mut self, arm: &'a Arm) {
        self.enter(&arm.attrs, line(arm.span()), PART, |inside| visit::visit_arm(inside, arm));
    }

    fn visit_field_value(&mut self, field: &'a FieldValue) {
        self.enter(&field.attrs, line(field.span()), PART, |inside| visit::visit_field_value(inside, field));
    }
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let renames = Renames::of(parsed);
    let mut found = Vec::new();
    for tree in parsed {
        let mut hatches = Hatches { source: tree.source, conditions: 0, bodies: 0, found: Vec::new() };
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
