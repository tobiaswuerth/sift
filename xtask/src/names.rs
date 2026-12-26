use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{
    Attribute, Expr, ExprMethodCall, Ident, ImplItemConst, ImplItemFn, ItemConst, ItemEnum, ItemFn, ItemImpl,
    ItemStatic, ItemStruct, ItemTrait, ItemType, ItemUnion, ItemUse, Lit, Macro, PatIdent, Path, TraitItem, Type,
    Visibility,
};

use crate::macros::{attributed, captured, inside};
use crate::sources::Source;
use crate::syntax::{Parsed, constant, line};

pub const UNUSED: &str = "is public and unused: remove it or use it";
pub const REFUSED: &str =
    "names an older layout: one format stands until the first release, so name the current thing it holds";
const REFUSED_WORDS: &[&str] = &["legacy", "oldest"];
const OWN_TYPE: &str = "Self";

#[derive(Default)]
struct Mentions {
    counted: BTreeMap<String, usize>,
    own: Vec<String>,
    own_methods: Vec<String>,
}

impl Mentions {
    fn mention(&mut self, name: String) {
        let count = self.counted.entry(name).or_default();
        *count = usize::saturating_add(*count, 1);
    }

    fn count_captures(&mut self, argument: &Expr) {
        if let Expr::Lit(literal) = argument
            && let Lit::Str(text) = &literal.lit
        {
            for name in captured(&text.value()) {
                self.mention(name);
            }
        }
    }
}

impl<'a> Visit<'a> for Mentions {
    fn visit_item_use(&mut self, _imported: &'a ItemUse) {}

    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.own.push(item.sig.ident.to_string());
        visit::visit_item_fn(self, item);
        self.own.pop();
    }

    fn visit_impl_item_fn(&mut self, item: &'a ImplItemFn) {
        self.own_methods.push(item.sig.ident.to_string());
        visit::visit_impl_item_fn(self, item);
        self.own_methods.pop();
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        if let Type::Path(named) = item.self_ty.as_ref() {
            named.path.segments.iter().for_each(|segment| self.visit_path_arguments(&segment.arguments));
        } else {
            self.visit_type(&item.self_ty);
        }
        self.visit_generics(&item.generics);
        item.trait_.iter().for_each(|promise| self.visit_path(&promise.0));
        item.items.iter().for_each(|held| self.visit_impl_item(held));
    }

    fn visit_attribute(&mut self, attribute: &'a Attribute) {
        for name in attributed(attribute).into_iter().flatten() {
            self.mention(name);
        }
        visit::visit_attribute(self, attribute);
    }

    fn visit_path(&mut self, path: &'a Path) {
        let mut parts = path.segments.iter().map(|segment| segment.ident.to_string());
        let again = parts.next().is_some_and(|first| first == OWN_TYPE)
            && parts.next().is_some_and(|method| self.own_methods.contains(&method))
            && parts.next().is_none();
        if again || path.get_ident().is_some_and(|name| self.own.contains(&name.to_string())) {
            return;
        }
        path.segments.iter().for_each(|segment| self.mention(segment.ident.to_string()));
        visit::visit_path(self, path);
    }

    fn visit_pat_ident(&mut self, named: &'a PatIdent) {
        if constant(named) {
            self.mention(named.ident.to_string());
        }
        visit::visit_pat_ident(self, named);
    }

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        let own = matches!(call.receiver.as_ref(), Expr::Path(owner) if owner.path.is_ident("self"))
            && self.own_methods.contains(&call.method.to_string());
        if !own {
            self.mention(call.method.to_string());
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        if let Some(inside) = inside(called) {
            for argument in &inside.expressions {
                self.count_captures(argument);
            }
            inside.visit(self);
        }
        visit::visit_macro(self, called);
    }
}

struct Declared {
    name: String,
    line: usize,
}

#[derive(Default)]
struct Declarations {
    found: Vec<Declared>,
}

impl Declarations {
    fn declare(&mut self, visibility: &Visibility, ident: &syn::Ident) {
        if matches!(visibility, Visibility::Public(_)) {
            self.found.push(Declared { name: ident.to_string(), line: line(ident.span()) });
        }
    }
}

impl<'a> Visit<'a> for Declarations {
    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.declare(&item.vis, &item.sig.ident);
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.declare(&item.vis, &item.ident);
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.declare(&item.vis, &item.ident);
        for variant in &item.variants {
            self.declare(&item.vis, &variant.ident);
        }
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.declare(&item.vis, &item.ident);
        for held in &item.items {
            if let TraitItem::Fn(method) = held {
                self.declare(&item.vis, &method.sig.ident);
            }
        }
    }

    fn visit_item_union(&mut self, item: &'a ItemUnion) {
        self.declare(&item.vis, &item.ident);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.declare(&item.vis, &item.ident);
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.declare(&item.vis, &item.ident);
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.declare(&item.vis, &item.ident);
    }

    fn visit_impl_item_fn(&mut self, item: &'a ImplItemFn) {
        self.declare(&item.vis, &item.sig.ident);
    }

    fn visit_impl_item_const(&mut self, item: &'a ImplItemConst) {
        self.declare(&item.vis, &item.ident);
    }
}

fn mentions<'a>(
    trees: impl Iterator<Item = &'a Parsed<'a>>,
    before: BTreeMap<String, usize>,
) -> BTreeMap<String, usize> {
    let mut mentions = Mentions { counted: before, ..Mentions::default() };
    for tree in trees {
        mentions.visit_file(&tree.file);
    }
    mentions.counted
}

#[derive(Default)]
struct Refusals {
    found: BTreeMap<usize, BTreeSet<String>>,
}

impl<'a> Visit<'a> for Refusals {
    fn visit_ident(&mut self, ident: &'a Ident) {
        let name = ident.to_string();
        let lowered = name.to_ascii_lowercase();
        if REFUSED_WORDS.iter().any(|word| lowered.contains(word)) {
            self.found.entry(line(ident.span())).or_default().insert(name);
        }
    }
}

fn product(source: &Source) -> bool {
    source.path.starts_with("crates/") && source.within().starts_with("src/") && !source.test() && !source.support()
}

fn refusals(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| product(tree.source)) {
        let mut refusals = Refusals::default();
        refusals.visit_file(&tree.file);
        for (at, names) in refusals.found {
            for name in names {
                found.push(format!("{}:{at}: {name} {REFUSED}", tree.source.path));
            }
        }
    }
    found
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let of_product = |tree: &&Parsed<'_>| !tree.source.test() && !tree.source.support();
    let product = mentions(parsed.iter().filter(of_product), BTreeMap::new());
    let all = mentions(parsed.iter().filter(|tree| !of_product(tree)), product.clone());
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| !tree.source.test()) {
        let seen = if tree.source.support() { &all } else { &product };
        let mut declarations = Declarations::default();
        declarations.visit_file(&tree.file);
        for unused in declarations.found.into_iter().filter(|declared| !seen.contains_key(&declared.name)) {
            found.push(format!("{}:{}: {} {UNUSED}", tree.source.path, unused.line, unused.name));
        }
    }
    found.extend(refusals(parsed));
    found
}
