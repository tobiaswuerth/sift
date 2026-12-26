use std::collections::BTreeMap;
use std::ops::Range;

use proc_macro2::Span;

use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, Expr, File, Ident, ImplItemConst, ImplItemFn, ItemConst, ItemFn, ItemImpl, ItemMod, ItemStatic,
    ItemTrait, Meta, PatIdent, Signature, TraitItemConst, TraitItemFn, Type, TypeParamBound,
};

use crate::blanks::packed;
use crate::sources::Source;

#[must_use]
pub fn line(span: Span) -> usize {
    span.start().line
}

#[must_use]
pub fn constant(named: &PatIdent) -> bool {
    named.subpat.is_none() && named.ident.to_string().starts_with(char::is_uppercase)
}

#[must_use]
pub fn last_line(span: Span) -> usize {
    span.end().line
}

#[must_use]
pub fn dense(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_whitespace()).collect()
}

#[must_use]
pub fn tokens(node: &impl quote::ToTokens) -> String {
    node.to_token_stream().to_string()
}

pub struct Parsed<'a> {
    pub source: &'a Source,
    pub file: File,
}

pub struct Trees<'a> {
    pub parsed: Vec<Parsed<'a>>,
    pub faults: Vec<String>,
}

#[must_use]
pub fn parse(sources: &[Source]) -> Trees<'_> {
    let mut trees = Trees { parsed: Vec::new(), faults: Vec::new() };
    for source in sources {
        match syn::parse_file(&source.lines.join("\n")) {
            Ok(file) => trees.parsed.push(Parsed { source, file }),
            Err(error) => {
                let at = line(error.span());
                trees.faults.push(format!("{}:{at}: this is no Rust: {error}", source.path));
            }
        }
    }
    trees
}

pub struct Function<'a> {
    pub path: &'a str,
    pub module: String,
    pub owner: String,
    pub given: bool,
    pub implemented: String,
    pub attributes: &'a [Attribute],
    pub signature: &'a Signature,
    pub block: Option<&'a Block>,
    pub context: Platform,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Any,
    Windows,
    Unix,
}

impl Platform {
    #[must_use]
    pub fn from_os(os: &str) -> Self {
        let names = [Self::Unix, Self::Windows];
        names.get(usize::from(os == "windows")).copied().unwrap_or(Self::Unix)
    }

    #[must_use]
    pub fn host() -> Self {
        Self::from_os(std::env::consts::OS)
    }

    #[must_use]
    pub const fn built_on(self, host: Self) -> bool {
        matches!((self, host), (Self::Any, _) | (Self::Windows, Self::Windows) | (Self::Unix, Self::Unix))
    }
}

impl Function<'_> {
    #[must_use]
    pub fn name(&self) -> String {
        self.signature.ident.to_string()
    }

    #[must_use]
    pub fn titled(&self) -> String {
        if self.owner.is_empty() { self.name() } else { format!("{}::{}", self.owner, self.name()) }
    }

    #[must_use]
    pub fn qualified(&self) -> String {
        if self.module.is_empty() { self.titled() } else { format!("{}::{}", self.module, self.titled()) }
    }

    #[must_use]
    pub fn line(&self) -> usize {
        line(self.signature.fn_token.span)
    }

    #[must_use]
    pub fn test(&self) -> bool {
        self.attributes
            .iter()
            .any(|attribute| attribute.path().segments.last().is_some_and(|last| last.ident == "test"))
    }

    #[must_use]
    pub fn lines(&self) -> Option<Range<usize>> {
        let block = self.block?;
        Some(self.line().saturating_sub(1)..last_line(block.brace_token.span.close()))
    }

    #[must_use]
    pub fn whole(&self) -> Option<Range<usize>> {
        let body = self.lines()?;
        let first = self.attributes.iter().map(|attribute| line(attribute.pound_token.span)).min();
        Some(first.map_or(body.start, |first| first.saturating_sub(1).min(body.start))..body.end)
    }

    #[must_use]
    pub fn platform(&self) -> Platform {
        let own = stated(self.attributes);
        if own == Platform::Any { self.context } else { own }
    }
}

fn stated(attributes: &[Attribute]) -> Platform {
    for attribute in attributes.iter().filter(|attribute| attribute.path().is_ident("cfg")) {
        let Meta::List(list) = &attribute.meta else { continue };
        match dense(&tokens(&list.tokens)).as_str() {
            "unix" | "not(windows)" => return Platform::Unix,
            "windows" | "not(unix)" => return Platform::Windows,
            _ => {}
        }
    }
    Platform::Any
}

struct Collector<'a> {
    path: &'a str,
    module: Vec<String>,
    owner: String,
    given: bool,
    implemented: String,
    context: Platform,
    found: Vec<Function<'a>>,
}

impl<'a> Collector<'a> {
    fn keep(&mut self, attributes: &'a [Attribute], signature: &'a Signature, block: Option<&'a Block>) {
        let (path, module, owner) = (self.path, self.module.join("::"), self.owner.clone());
        let (given, implemented) = (self.given, self.implemented.clone());
        let context = self.context;
        self.found.push(Function { path, module, owner, given, implemented, attributes, signature, block, context });
    }

    fn restrict(&mut self, attributes: &'a [Attribute], inside: impl FnOnce(&mut Self)) {
        let previous = self.context;
        let own = stated(attributes);
        if own != Platform::Any {
            self.context = own;
        }
        inside(self);
        self.context = previous;
    }
}

#[must_use]
pub fn owner_of(owner: &Type) -> String {
    if let Type::TraitObject(object) = owner {
        let promised = object.bounds.iter().find_map(|bound| {
            let TypeParamBound::Trait(promise) = bound else { return None };
            promise.path.segments.last().map(|last| format!("dyn {}", last.ident))
        });
        return promised.unwrap_or_else(|| "impl".to_owned());
    }
    let Type::Path(path) = owner else { return "impl".to_owned() };
    path.path.segments.last().map_or_else(String::new, |last| last.ident.to_string())
}

impl<'a> Visit<'a> for Collector<'a> {
    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        self.module.push(item.ident.to_string());
        self.restrict(&item.attrs, |inside| visit::visit_item_mod(inside, item));
        self.module.pop();
    }

    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        let owner = std::mem::take(&mut self.owner);
        let given = std::mem::replace(&mut self.given, false);
        self.keep(&item.attrs, &item.sig, Some(&item.block));
        visit::visit_item_fn(self, item);
        self.owner = owner;
        self.given = given;
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        let owner = std::mem::replace(&mut self.owner, owner_of(&item.self_ty));
        let given = std::mem::replace(&mut self.given, item.trait_.is_some());
        let promised = item.trait_.as_ref().and_then(|promise| promise.0.segments.last());
        let implemented = promised.map_or_else(String::new, |last| last.ident.to_string());
        let implemented = std::mem::replace(&mut self.implemented, implemented);
        self.restrict(&item.attrs, |inside| visit::visit_item_impl(inside, item));
        self.owner = owner;
        self.given = given;
        self.implemented = implemented;
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        let owner = std::mem::replace(&mut self.owner, item.ident.to_string());
        self.restrict(&item.attrs, |inside| visit::visit_item_trait(inside, item));
        self.owner = owner;
    }

    fn visit_impl_item_fn(&mut self, item: &'a ImplItemFn) {
        self.keep(&item.attrs, &item.sig, Some(&item.block));
        visit::visit_impl_item_fn(self, item);
    }

    fn visit_trait_item_fn(&mut self, item: &'a TraitItemFn) {
        self.keep(&item.attrs, &item.sig, item.default.as_ref());
        visit::visit_trait_item_fn(self, item);
    }
}

#[must_use]
pub fn functions<'a>(parsed: &'a Parsed<'a>) -> Vec<Function<'a>> {
    let mut collector = Collector {
        path: &parsed.source.path,
        module: Vec::new(),
        owner: String::new(),
        given: false,
        implemented: String::new(),
        context: Platform::Any,
        found: Vec::new(),
    };
    collector.visit_file(&parsed.file);
    collector.found
}

pub struct Loose<'a> {
    pub name: String,
    pub value: &'a Expr,
}

#[derive(Default)]
struct Values<'a> {
    found: Vec<Loose<'a>>,
}

impl<'a> Values<'a> {
    fn note(&mut self, name: &Ident, value: &'a Expr) {
        self.found.push(Loose { name: name.to_string(), value });
    }
}

impl<'a> Visit<'a> for Values<'a> {
    fn visit_item_fn(&mut self, _judged: &'a ItemFn) {}

    fn visit_impl_item_fn(&mut self, _judged: &'a ImplItemFn) {}

    fn visit_trait_item_fn(&mut self, _judged: &'a TraitItemFn) {}

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.note(&item.ident, &item.expr);
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.note(&item.ident, &item.expr);
    }

    fn visit_impl_item_const(&mut self, item: &'a ImplItemConst) {
        self.note(&item.ident, &item.expr);
    }

    fn visit_trait_item_const(&mut self, item: &'a TraitItemConst) {
        if let Some((_, value)) = &item.default {
            self.note(&item.ident, value);
        }
    }
}

#[must_use]
pub fn loose<'a>(parsed: &'a Parsed<'a>) -> Vec<Loose<'a>> {
    let mut values = Values::default();
    values.visit_file(&parsed.file);
    values.found
}

pub struct Keyed<'a> {
    pub key: String,
    pub text: String,
    pub function: Function<'a>,
}

#[must_use]
pub fn holds(parsed: &[Parsed<'_>], package: &str) -> bool {
    parsed.iter().any(|tree| tree.source.path.starts_with(&format!("{package}/src/")))
}

#[must_use]
pub fn keyed<'a>(parsed: &'a Parsed<'a>, joint: &str) -> Vec<Keyed<'a>> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut found = Vec::new();
    for function in functions(parsed) {
        let Some(lines) = function.whole() else { continue };
        let text = packed(parsed.source.lines.get(lines).unwrap_or_default());
        let plain = format!("{}{joint}{}", parsed.source.within(), function.qualified());
        let count = seen.entry(plain.clone()).or_default();
        *count = usize::saturating_add(*count, 1);
        let key = if *count > 1 { format!("{plain}#{count}") } else { plain };
        found.push(Keyed { key, text, function });
    }
    found
}
