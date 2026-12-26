use std::collections::{BTreeMap, BTreeSet};

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Fields, ImplItemConst, ItemConst, ItemEnum, ItemStruct, ItemType, ItemUse, Type, TypePath, TypeReference,
    TypeSlice, Variant,
};

use crate::imports::imports;
use crate::limits::{LOCAL, Limits, OWN_FIELD, Tie};
use crate::syntax::{Parsed, functions, line, tokens};

pub const OWNED_SLICE: &str = "[]";
const INTEGERS: &[&str] = &["usize", "u64", "u32", "u16", "u8", "u128", "isize", "i64", "i32", "i16", "i8", "i128"];
const SHARING: &[&str] = &[
    "Barrier",
    "Condvar",
    "JoinHandle",
    "LazyLock",
    "Mutex",
    "Notify",
    "OnceCell",
    "OnceLock",
    "Receiver",
    "RwLock",
    "Semaphore",
    "Sender",
    "SyncSender",
];
const ATOMIC_KIND: &str = "Atomic";

pub struct Field {
    pub name: String,
    pub line: usize,
    pub kind: String,
}

pub struct Shape {
    pub path: String,
    pub name: String,
    pub fields: Vec<Field>,
}

#[derive(Default)]
pub struct Catalog {
    shapes: Vec<Shape>,
    aliases: BTreeMap<String, String>,
    constants: BTreeMap<String, BTreeSet<String>>,
    uses: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    vocabulary: BTreeMap<String, BTreeSet<String>>,
}

struct Gather<'a> {
    path: &'a str,
    catalog: &'a mut Catalog,
}

impl Gather<'_> {
    fn fields(fields: &Fields) -> Vec<Field> {
        match fields {
            Fields::Named(named) => named
                .named
                .iter()
                .filter_map(|field| {
                    let ident = field.ident.as_ref()?;
                    Some(Field { name: ident.to_string(), line: line(ident.span()), kind: tokens(&field.ty) })
                })
                .collect(),
            Fields::Unnamed(unnamed) => unnamed
                .unnamed
                .iter()
                .enumerate()
                .map(|(index, field)| Field {
                    name: index.to_string(),
                    line: line(field.ty.span()),
                    kind: tokens(&field.ty),
                })
                .collect(),
            Fields::Unit => Vec::new(),
        }
    }
}

impl<'a> Visit<'a> for Gather<'_> {
    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        let shape =
            Shape { path: self.path.to_owned(), name: item.ident.to_string(), fields: Self::fields(&item.fields) };
        self.catalog.shapes.push(shape);
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        let named = |variant: &'a Variant| {
            let held = Self::fields(&variant.fields).into_iter();
            held.map(move |field| Field { name: format!("{}.{}", variant.ident, field.name), ..field })
        };
        let fields = item.variants.iter().flat_map(named).collect();
        self.catalog.shapes.push(Shape { path: self.path.to_owned(), name: item.ident.to_string(), fields });
        visit::visit_item_enum(self, item);
    }

    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item) {
            let named = imported.path.last().filter(|last| **last != imported.alias && imported.alias != "_");
            if let Some(last) = named.filter(|_| !imported.glob()) {
                self.catalog.alias(&imported.alias, last);
            }
        }
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.catalog.alias(&item.ident.to_string(), &tokens(&item.ty));
        visit::visit_item_type(self, item);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        if int_type(&item.ty) {
            self.catalog.constants.entry(self.path.to_owned()).or_default().insert(item.ident.to_string());
        }
        visit::visit_item_const(self, item);
    }

    fn visit_impl_item_const(&mut self, item: &'a ImplItemConst) {
        if int_type(&item.ty) {
            self.catalog.constants.entry(self.path.to_owned()).or_default().insert(item.ident.to_string());
        }
        visit::visit_impl_item_const(self, item);
    }
}

#[derive(Default)]
struct TypeNames {
    names: BTreeSet<String>,
}

impl<'a> Visit<'a> for TypeNames {
    fn visit_type_path(&mut self, path: &'a TypePath) {
        let _inserted = path.path.segments.last().map(|last| self.names.insert(last.ident.to_string()));
        visit::visit_type_path(self, path);
    }

    fn visit_type_slice(&mut self, slice: &'a TypeSlice) {
        self.names.insert(OWNED_SLICE.to_owned());
        visit::visit_type_slice(self, slice);
    }

    fn visit_type_reference(&mut self, reference: &'a TypeReference) {
        let behind = reference.elem.as_ref();
        self.visit_type(if let Type::Slice(borrowed) = behind { &borrowed.elem } else { behind });
    }
}

fn int_type(kind: &Type) -> bool {
    let Type::Path(path) = kind else { return false };
    path.path.segments.last().is_some_and(|last| INTEGERS.contains(&last.ident.to_string().as_str()))
}

fn names_of(text: &str) -> BTreeSet<String> {
    let Ok(kind) = syn::parse_str::<Type>(text) else { return BTreeSet::new() };
    let mut named = TypeNames::default();
    named.visit_type(&kind);
    named.names
}

fn referenced(text: &str, aliases: &BTreeMap<String, String>) -> BTreeSet<String> {
    let mut names = names_of(text);
    let mut seen = BTreeSet::new();
    let mut pending: Vec<String> = names.iter().cloned().collect();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(alias) = aliases.get(&name) {
            for next in names_of(alias) {
                names.insert(next.clone());
                pending.push(next);
            }
        }
    }
    names
}

#[must_use]
pub fn product<'a>(parsed: &'a [Parsed<'a>]) -> Vec<&'a Parsed<'a>> {
    parsed
        .iter()
        .filter(|tree| tree.source.path.starts_with("crates/") && !tree.source.test() && !tree.source.support())
        .collect()
}

fn uses(parsed: &[Parsed<'_>]) -> BTreeMap<String, BTreeMap<String, BTreeSet<String>>> {
    let mut found: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for tree in product(parsed) {
        let fields = found.entry(tree.source.path.clone()).or_default();
        for function in functions(tree) {
            let Some(block) = function.block else { continue };
            for Tie { field, name } in Limits::of(block).tied() {
                let held = match field.strip_prefix(OWN_FIELD) {
                    Some(own) if function.owner.is_empty() => own.to_owned(),
                    Some(own) => format!("{}::{own}", function.owner),
                    None => field.clone(),
                };
                fields.entry(held).or_default().insert(name.clone());
            }
        }
    }
    found
}

fn asserting(words: &[&str]) -> bool {
    words.iter().any(|word| matches!(*word, "assert" | "assert_eq" | "assert_ne") || word.starts_with("assert_"))
}

fn vocabulary(parsed: &[Parsed<'_>]) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for tree in parsed.iter().filter(|tree| tree.source.test() || tree.source.support()) {
        let words = found.entry(tree.source.package()).or_default();
        for function in functions(tree) {
            let Some(block) = function.block else { continue };
            let text = tokens(block);
            let split: Vec<&str> = text.split(|letter: char| !(letter.is_alphanumeric() || letter == '_')).collect();
            if asserting(&split) {
                words.extend(split.into_iter().filter(|word| !word.is_empty()).map(str::to_owned));
            }
        }
    }
    found
}

fn package(path: &str) -> String {
    path.split('/').take(2).collect::<Vec<_>>().join("/")
}

fn shared(shape: &Shape, aliases: &BTreeMap<String, String>) -> bool {
    let mut names = shape.fields.iter().flat_map(|field| referenced(&field.kind, aliases));
    names.any(|name| SHARING.contains(&name.as_str()) || name.starts_with(ATOMIC_KIND))
}

impl Catalog {
    fn alias(&mut self, name: &str, meant: &str) {
        let held = self.aliases.entry(name.to_owned()).or_default();
        *held = if held.is_empty() { meant.to_owned() } else { format!("({held}, {meant})") };
    }

    #[must_use]
    pub fn of(parsed: &[Parsed<'_>]) -> Self {
        let mut catalog = Self::default();
        for tree in product(parsed) {
            let mut gather = Gather { path: &tree.source.path, catalog: &mut catalog };
            gather.visit_file(&tree.file);
        }
        catalog.vocabulary = vocabulary(parsed);
        catalog.uses = uses(parsed);
        catalog
    }

    fn behind(&self, name: &str) -> BTreeSet<String> {
        let shapes = self.shapes.iter().filter(|shape| shape.name == name).flat_map(|shape| &shape.fields);
        let kinds = shapes.map(|field| &field.kind).chain(self.aliases.get(name));
        kinds.flat_map(|kind| self.referenced(kind)).collect()
    }

    #[must_use]
    pub fn referenced(&self, kind: &str) -> BTreeSet<String> {
        referenced(kind, &self.aliases)
    }

    #[must_use]
    pub fn lasting(&self) -> Vec<&Shape> {
        let known: BTreeSet<&str> = self.shapes.iter().map(|shape| shape.name.as_str()).collect();
        let roots = self.shapes.iter().filter(|shape| shared(shape, &self.aliases)).map(|shape| shape.name.clone());
        let mut reached: BTreeSet<String> = roots.collect();
        let mut pending: Vec<String> = reached.iter().cloned().collect();
        while let Some(name) = pending.pop() {
            let known = |next: &String| known.contains(next.as_str()) || self.aliases.contains_key(next);
            let fresh = self.behind(&name).into_iter().filter(|next| known(next) && !reached.contains(next));
            let fresh: Vec<String> = fresh.collect();
            reached.extend(fresh.iter().cloned());
            pending.extend(fresh);
        }
        self.shapes.iter().filter(|shape| reached.contains(&shape.name)).collect()
    }

    #[must_use]
    pub fn bounded(&self, path: &str, shape: &str, field: &str) -> bool {
        let used = field.split_once('.').map_or_else(|| field.to_owned(), |(_, name)| format!("{LOCAL}{name}"));
        let own = package(path);
        let constant =
            |name: &String| self.constants.iter().any(|(file, held)| package(file) == own && held.contains(name));
        let fields = self.uses.get(path);
        let tied = |key: &String| fields.and_then(|fields| fields.get(key)).into_iter().flatten();
        let names: Vec<&String> = tied(&used).chain(tied(&format!("{shape}::{used}"))).collect();
        let words = self.vocabulary.get(&own);
        words.is_some_and(|words| names.iter().any(|name| constant(name) && words.contains(*name)))
    }
}
