use std::collections::{BTreeSet, HashMap};

use syn::visit::{self, Visit};
use syn::{
    Field, Fields, GenericArgument, ImplItemConst, ImplItemType, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemStatic,
    ItemStruct, ItemTrait, ItemType, ItemUse, Path, PathArguments, PathSegment, ReturnType, Signature, TraitItemConst,
    Type, TypeParam, TypeParamBound, TypePath, TypeTuple, Variant,
};

use crate::bans::{Scope, owned, scoped};
use crate::fallible::RESULT;
use crate::imports::imports;
use crate::owners::ANY_ERROR_ENDS;
use crate::paths::path_line;
use crate::syntax::{Function, Parsed, functions, line};
use crate::verbs::participle;

pub const TUPLE: &str = "a tuple in a signature, a field or a type name: make it a struct with named fields";
pub const TEXT_ERROR: &str = "an error as text: return an error type, and make its text where it is shown";
pub const ANY_ERROR: &str = "an error of any kind: give the crate's own error type, whose cases a caller can tell";
pub const TWICE: &str = "give each type and each constant a name of its own, so that a name means one thing";
pub const PARTICIPLE: &str = "a function that only acts is named by a verb: publish, not published";

const TEXTS: &[&str] = &["String", "str"];
const ANY_KIND: &str = "Error";
const HOLDERS: &[&str] = &["Box", "Cow", "Rc", "Arc"];

struct Typed<'a> {
    path: &'a str,
    aliased: &'a Aliased,
    within: usize,
    given: bool,
    owned_errors: bool,
    found: Vec<String>,
}

impl Typed<'_> {
    fn fault(&mut self, line: usize, said: &str) {
        self.found.push(format!("{}:{line}: {said}", self.path));
    }

    fn refuse_positional(&mut self, fields: &Fields, at: usize) {
        if let Fields::Unnamed(unnamed) = fields
            && unnamed.unnamed.len() > 1
        {
            self.fault(at, TUPLE);
        }
    }
}

fn text(kind: &Type, texts: &BTreeSet<String>) -> bool {
    if let Type::Reference(reference) = kind {
        return text(&reference.elem, texts);
    }
    let Type::Path(path) = kind else { return false };
    path.path.segments.last().is_some_and(|last| {
        let name = last.ident.to_string();
        let held = HOLDERS.contains(&name.as_str()) && types(path).into_iter().any(|inner| text(inner, texts));
        TEXTS.contains(&name.as_str()) || texts.contains(&name) || held
    })
}

#[derive(Default)]
struct Aliased {
    texts: BTreeSet<String>,
    results: BTreeSet<String>,
    errors: BTreeSet<String>,
    error_objects: BTreeSet<String>,
    grown: bool,
}

impl<'a> Visit<'a> for Aliased {
    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item).into_iter().filter(|imported| !imported.glob() && imported.alias != "_") {
            let last = imported.path.last().cloned().unwrap_or_default();
            if last == RESULT {
                self.results.insert(imported.alias.clone());
            }
            if last == ANY_KIND {
                self.errors.insert(imported.alias.clone());
            }
            let text = TEXTS.contains(&last.as_str()) || self.texts.contains(&last);
            self.grown |= text && self.texts.insert(imported.alias);
        }
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        if text(&item.ty, &self.texts) && self.texts.insert(item.ident.to_string()) {
            self.grown = true;
        }
        if any_error(&item.ty, self) && self.error_objects.insert(item.ident.to_string()) {
            self.grown = true;
        }
    }
}

fn aliased(code: &[&Parsed<'_>]) -> Aliased {
    let mut aliases = Aliased { grown: true, ..Aliased::default() };
    while aliases.grown {
        aliases.grown = false;
        for tree in code {
            aliases.visit_file(&tree.file);
        }
    }
    aliases
}

fn any_error(kind: &Type, aliased: &Aliased) -> bool {
    let known = |path: &Path| {
        let named = |last: &PathSegment| last.ident == ANY_KIND || aliased.errors.contains(&last.ident.to_string());
        path.segments.last().is_some_and(named)
    };
    let error = |bound: &TypeParamBound| matches!(bound, TypeParamBound::Trait(given) if known(&given.path));
    if let Type::TraitObject(object) = kind {
        return object.bounds.iter().any(error);
    }
    let objects = &aliased.error_objects;
    matches!(kind, Type::Path(named) if named.path.get_ident().is_some_and(|name| objects.contains(&name.to_string())))
}

fn boxed_error(path: &Path, aliased: &Aliased) -> bool {
    path.segments.iter().any(|segment| kinds(&segment.arguments).into_iter().any(|kind| any_error(kind, aliased)))
}

fn types(path: &TypePath) -> Vec<&Type> {
    path.path.segments.last().map_or_else(Vec::new, |last| kinds(&last.arguments))
}

fn kinds(arguments: &PathArguments) -> Vec<&Type> {
    let PathArguments::AngleBracketed(given) = arguments else { return Vec::new() };
    let kinds = given
        .args
        .iter()
        .filter_map(|argument| if let GenericArgument::Type(kind) = argument { Some(kind) } else { None });
    kinds.collect()
}

fn result(path: &TypePath, results: &BTreeSet<String>) -> bool {
    path.path.segments.last().is_some_and(|last| last.ident == RESULT || results.contains(&last.ident.to_string()))
}

impl<'a> Visit<'a> for Typed<'a> {
    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        let given = std::mem::replace(&mut self.given, item.trait_.is_some());
        visit::visit_item_impl(self, item);
        self.given = given;
    }

    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        let given = std::mem::replace(&mut self.given, false);
        visit::visit_item_fn(self, item);
        self.given = given;
    }

    fn visit_type_param(&mut self, parameter: &'a TypeParam) {
        for bound in &parameter.bounds {
            self.visit_type_param_bound(bound);
        }
        let named = usize::from(!self.given);
        self.within = self.within.saturating_add(named);
        if let Some((_, kind)) = &parameter.default {
            self.visit_type(kind);
        }
        self.within = self.within.saturating_sub(named);
    }

    fn visit_impl_item_const(&mut self, item: &'a ImplItemConst) {
        self.within = self.within.saturating_add(1);
        self.visit_type(&item.ty);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_trait_item_const(&mut self, item: &'a TraitItemConst) {
        self.within = self.within.saturating_add(1);
        self.visit_type(&item.ty);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_signature(&mut self, signature: &'a Signature) {
        if self.given {
            return;
        }
        self.within = self.within.saturating_add(1);
        visit::visit_signature(self, signature);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.refuse_positional(&item.fields, line(item.ident.span()));
        visit::visit_item_struct(self, item);
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.refuse_positional(&variant.fields, line(variant.ident.span()));
        visit::visit_variant(self, variant);
    }

    fn visit_field(&mut self, field: &'a Field) {
        self.within = self.within.saturating_add(1);
        visit::visit_field(self, field);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.within = self.within.saturating_add(1);
        visit::visit_item_type(self, item);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_impl_item_type(&mut self, item: &'a ImplItemType) {
        self.within = self.within.saturating_add(1);
        visit::visit_impl_item_type(self, item);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.within = self.within.saturating_add(1);
        self.visit_type(&item.ty);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.within = self.within.saturating_add(1);
        self.visit_type(&item.ty);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_path(&mut self, path: &'a Path) {
        if self.owned_errors && boxed_error(path, self.aliased) {
            self.fault(path_line(path), ANY_ERROR);
        }
        visit::visit_path(self, path);
    }

    fn visit_type_tuple(&mut self, tuple: &'a TypeTuple) {
        if self.within > 0 && tuple.elems.len() > 1 {
            self.fault(line(tuple.paren_token.span.open()), TUPLE);
        }
        visit::visit_type_tuple(self, tuple);
    }

    fn visit_type_path(&mut self, path: &'a TypePath) {
        if self.within > 0
            && result(path, &self.aliased.results)
            && matches!(types(path).as_slice(), [_, error] if text(error, &self.aliased.texts))
        {
            let at = path.path.segments.first().map_or(0, |first| line(first.ident.span()));
            self.fault(at, TEXT_ERROR);
        }
        visit::visit_type_path(self, path);
    }
}

struct Named<'a> {
    path: &'a str,
    types: Vec<Defined<'a>>,
    constants: Vec<Defined<'a>>,
}

struct Defined<'a> {
    name: String,
    path: &'a str,
    line: usize,
}

impl<'a> Named<'a> {
    fn defined(&self, ident: &syn::Ident) -> Defined<'a> {
        Defined { name: ident.to_string(), path: self.path, line: line(ident.span()) }
    }
}

impl<'a> Visit<'a> for Named<'a> {
    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.types.push(self.defined(&item.ident));
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.types.push(self.defined(&item.ident));
        visit::visit_item_enum(self, item);
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.types.push(self.defined(&item.ident));
        visit::visit_item_trait(self, item);
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.types.push(self.defined(&item.ident));
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        if item.ident != "_" {
            self.constants.push(self.defined(&item.ident));
        }
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.constants.push(self.defined(&item.ident));
    }
}

fn twice(defined: &[Defined<'_>]) -> Vec<String> {
    let mut first: HashMap<&str, &str> = HashMap::new();
    let mut found = Vec::new();
    for one in defined {
        match first.get(one.name.as_str()) {
            Some(before) => {
                let (path, line, name) = (one.path, one.line, &one.name);
                found.push(format!("{path}:{line}: {name} is defined in {before} too: {TWICE}"));
            }
            None => drop(first.insert(&one.name, one.path)),
        }
    }
    found
}

fn nothing(kind: &Type) -> bool {
    matches!(kind, Type::Tuple(tuple) if tuple.elems.is_empty())
}

fn acts(signature: &Signature, results: &BTreeSet<String>) -> bool {
    let ReturnType::Type(_, kind) = &signature.output else { return true };
    if let Type::Path(path) = kind.as_ref()
        && result(path, results)
    {
        return types(path).first().is_none_or(|first| nothing(first));
    }
    nothing(kind)
}

fn misnamed(function: &Function<'_>, results: &BTreeSet<String>) -> Option<String> {
    let named = !function.given && acts(function.signature, results) && participle(&function.name());
    named.then(|| format!("{}:{}: {}: {PARTICIPLE}", function.path, function.line(), function.titled()))
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let code: Vec<&Parsed<'_>> = parsed.iter().filter(|tree| !tree.source.test()).collect();
    let aliased = aliased(&code);
    let mut found = Vec::new();
    for tree in &code {
        let owned_errors = scoped(tree.source, Scope::Product) && !owned(ANY_ERROR_ENDS, &tree.source.path);
        let mut typed = Typed {
            path: &tree.source.path,
            aliased: &aliased,
            within: 0,
            given: false,
            owned_errors,
            found: Vec::new(),
        };
        typed.visit_file(&tree.file);
        found.append(&mut typed.found);
        found.extend(functions(tree).iter().filter_map(|function| misnamed(function, &aliased.results)));
    }
    for top in ["crates/", "xtask/"] {
        let mut named = Named { path: "", types: Vec::new(), constants: Vec::new() };
        for tree in code.iter().filter(|tree| tree.source.path.starts_with(top)) {
            named.path = &tree.source.path;
            named.visit_file(&tree.file);
        }
        found.extend(twice(&named.types));
        found.extend(twice(&named.constants));
    }
    found
}
