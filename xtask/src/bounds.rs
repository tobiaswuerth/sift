use std::collections::{BTreeMap, BTreeSet};

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Expr, ExprCall, ExprField, ExprPath, Fields, ItemConst, ItemStruct, ItemType, Member, Type, TypePath,
    TypeReference, TypeSlice,
};

use crate::allowed::Allowed;
use crate::imports::{Renames, Resolver};
use crate::paths::path_line;
use crate::syntax::{Parsed, functions, line, loose, tokens};

pub const UNBOUNDED_CHANNEL: &str = "a channel without a capacity: use a channel with a capacity, such as \
                                     sync_channel(CONST), and give the constant its bound in a test";
pub const UNBOUNDED_FIELD: &str = "a collection field of a long-lived type without a bound: name a constant in \
                                   this module that a test asserts as its bound, or the reviewer lists the place \
                                   with its reason in xtask/src/unbounded.rs, or in xtask/src/sized.rs where it \
                                   grows with the input by design";
pub const UNNEEDED_BOUND: &str = "is listed as a bound in xtask/src/unbounded.rs or xtask/src/sized.rs and nothing \
                                  there needs it: remove the entry";
const OWNED_SLICE: &str = "[]";
const COLLECTIONS: &[&str] =
    &["Vec", "VecDeque", "HashMap", "BTreeMap", "HashSet", "BTreeSet", "BinaryHeap", "LinkedList", OWNED_SLICE];
const INTEGERS: &[&str] = &["usize", "u64", "u32", "u16", "u8", "u128", "isize", "i64", "i32", "i16", "i8", "i128"];
const ROOTS: &[&str] = &["Engine", "Collection", "Worker", "Process", "Calls", "Run", "Pass", "Chain"];

struct Field {
    name: String,
    line: usize,
    kind: String,
}

struct Shape {
    path: String,
    name: String,
    fields: Vec<Field>,
}

#[derive(Default)]
struct Catalog {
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

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.catalog.aliases.insert(item.ident.to_string(), tokens(&item.ty));
        visit::visit_item_type(self, item);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        if int_type(&item.ty) {
            self.catalog.constants.entry(self.path.to_owned()).or_default().insert(item.ident.to_string());
        }
        visit::visit_item_const(self, item);
    }
}

#[derive(Default)]
struct Used {
    fields: BTreeSet<String>,
    names: BTreeSet<String>,
}

impl<'a> Visit<'a> for Used {
    fn visit_expr_field(&mut self, field: &'a ExprField) {
        if let Member::Named(name) = &field.member {
            self.fields.insert(name.to_string());
        }
        visit::visit_expr_field(self, field);
    }

    fn visit_expr_path(&mut self, path: &'a ExprPath) {
        let _inserted = path.path.segments.last().map(|last| self.names.insert(last.ident.to_string()));
        visit::visit_expr_path(self, path);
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

struct Caught {
    line: usize,
    kind: String,
}

struct Channels<'r> {
    resolver: &'r Resolver<'r>,
    found: Vec<Caught>,
}

impl<'a> Visit<'a> for Channels<'_> {
    fn visit_expr_call(&mut self, call: &'a ExprCall) {
        if let Expr::Path(named) = call.func.as_ref() {
            let empty = call.args.is_empty();
            let resolved = self.resolver.resolved(&named.path);
            let mut lasts = resolved.iter().filter_map(|path| path.rsplit("::").next());
            if let Some(last) = lasts.find(|last| *last == "unbounded_channel" || (*last == "channel" && empty)) {
                self.found.push(Caught { line: path_line(&named.path), kind: last.to_owned() });
            }
        }
        visit::visit_expr_call(self, call);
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

fn product<'a>(parsed: &'a [Parsed<'a>]) -> Vec<&'a Parsed<'a>> {
    parsed
        .iter()
        .filter(|tree| tree.source.path.starts_with("crates/") && !tree.source.test() && !tree.source.support())
        .collect()
}

fn gather(parsed: &[Parsed<'_>]) -> Catalog {
    let mut catalog = Catalog::default();
    for tree in product(parsed) {
        let mut gather = Gather { path: &tree.source.path, catalog: &mut catalog };
        gather.visit_file(&tree.file);
    }
    catalog.vocabulary = vocabulary(parsed);
    catalog.uses = uses(parsed);
    catalog
}

fn uses(parsed: &[Parsed<'_>]) -> BTreeMap<String, BTreeMap<String, BTreeSet<String>>> {
    let mut found: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for tree in product(parsed) {
        let fields = found.entry(tree.source.path.clone()).or_default();
        for function in functions(tree) {
            let Some(block) = function.block else { continue };
            let mut used = Used::default();
            used.visit_block(block);
            for field in &used.fields {
                fields.entry(field.clone()).or_default().extend(used.names.iter().cloned());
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

fn reachable(catalog: &Catalog) -> BTreeSet<String> {
    let known_names: BTreeSet<&str> = catalog.shapes.iter().map(|shape| shape.name.as_str()).collect();
    let mut known: BTreeSet<String> = ROOTS.iter().map(|root| (*root).to_owned()).collect();
    let mut pending: Vec<String> = known.iter().cloned().collect();
    while let Some(name) = pending.pop() {
        let fields = catalog.shapes.iter().filter(|shape| shape.name == name).flat_map(|shape| &shape.fields);
        let alias = catalog.aliases.get(&name);
        let referenced: BTreeSet<String> = fields
            .flat_map(|field| referenced(&field.kind, &catalog.aliases))
            .chain(alias.map_or_else(BTreeSet::new, |text| referenced(text, &catalog.aliases)))
            .collect();
        for next in referenced {
            if (known_names.contains(next.as_str()) || catalog.aliases.contains_key(&next))
                && known.insert(next.clone())
            {
                pending.push(next);
            }
        }
    }
    known
}

fn bounded(catalog: &Catalog, path: &str, field: &str) -> bool {
    let constants = catalog.constants.get(path);
    let names = catalog.uses.get(path).and_then(|fields| fields.get(field));
    let words = catalog.vocabulary.get(&package(path));
    constants.zip(names).zip(words).is_some_and(|((constants, names), words)| {
        names.iter().any(|name| constants.contains(name) && words.contains(name))
    })
}

fn allowed_out(allowed: &[Allowed], needed: &mut [bool], place: &str, kind: &str) -> bool {
    let Some(index) = allowed.iter().position(|entry| entry.place == place && entry.kind == kind) else {
        return false;
    };
    let _marked = needed.get_mut(index).map(|slot| *slot = true);
    true
}

fn channel_faults(tree: &Parsed<'_>, resolver: &Resolver<'_>, allowed: &[Allowed], needed: &mut [bool]) -> Vec<String> {
    let path = tree.source.path.as_str();
    let mut found = Vec::new();
    let mut judge = |titled: &str, visit: &dyn Fn(&mut Channels<'_>)| {
        let mut channels = Channels { resolver, found: Vec::new() };
        visit(&mut channels);
        for Caught { line, kind } in channels.found {
            if !allowed_out(allowed, needed, &format!("{path} {titled}"), &kind) {
                found.push(format!("{path}:{line}: {titled}: {kind}: {UNBOUNDED_CHANNEL}"));
            }
        }
    };
    for function in functions(tree) {
        judge(&function.titled(), &|channels| function.block.into_iter().for_each(|block| channels.visit_block(block)));
    }
    for held in loose(tree) {
        judge(&held.name, &|channels| channels.visit_expr(held.value));
    }
    found
}

fn field_faults(
    catalog: &Catalog,
    reachable: &BTreeSet<String>,
    allowed: &[Allowed],
    needed: &mut [bool],
) -> Vec<String> {
    let mut found = Vec::new();
    for shape in &catalog.shapes {
        if !reachable.contains(&shape.name) {
            continue;
        }
        let place = format!("{} {}", shape.path, shape.name);
        for field in &shape.fields {
            let collection =
                referenced(&field.kind, &catalog.aliases).iter().any(|name| COLLECTIONS.contains(&name.as_str()));
            if !collection {
                continue;
            }
            if allowed_out(allowed, needed, &place, &field.name) {
                continue;
            }
            if !bounded(catalog, &shape.path, &field.name) {
                found.push(format!("{}:{}: {}.{}: {UNBOUNDED_FIELD}", shape.path, field.line, shape.name, field.name));
            }
        }
    }
    found
}

fn idle(parsed: &[Parsed<'_>], allowed: &[Allowed], needed: &[bool]) -> Vec<String> {
    let present = |place: &str| {
        let file = place.split_once(' ').map_or(place, |(file, _)| file);
        parsed.iter().any(|tree| tree.source.path == file)
    };
    allowed
        .iter()
        .zip(needed)
        .filter(|(entry, needed)| !**needed && present(entry.place))
        .map(|(entry, _)| format!("{} {} {UNNEEDED_BOUND}", entry.place, entry.kind))
        .collect()
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], allowed: &[Allowed]) -> Vec<String> {
    let catalog = gather(parsed);
    let reachable = reachable(&catalog);
    let renames = Renames::of(parsed);
    let mut needed = vec![false; allowed.len()];
    let mut found = Vec::new();
    for tree in product(parsed) {
        let resolver = Resolver::of(tree, &renames);
        found.extend(channel_faults(tree, &resolver, allowed, &mut needed));
    }
    found.extend(field_faults(&catalog, &reachable, allowed, &mut needed));
    found.extend(idle(parsed, allowed, &needed));
    found
}
