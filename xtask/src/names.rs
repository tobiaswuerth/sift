use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{
    Expr, ExprMethodCall, Ident, ImplItemConst, ImplItemFn, ItemConst, ItemEnum, ItemFn, ItemStatic, ItemStruct,
    ItemTrait, ItemType, ItemUse, Lit, Macro, Path, Visibility,
};

use crate::macros::{arguments, captured};
use crate::sources::Source;
use crate::syntax::{Parsed, line};

pub const UNUSED: &str = "is public and unused: remove it or use it";
pub const REFUSED: &str =
    "names an older layout: one format stands until the first release, so name the current thing it holds";
const REFUSED_WORDS: &[&str] = &["legacy", "oldest"];

#[derive(Default)]
struct Mentions {
    counted: BTreeMap<String, usize>,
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

    fn visit_path(&mut self, path: &'a Path) {
        path.segments.iter().for_each(|segment| self.mention(segment.ident.to_string()));
        visit::visit_path(self, path);
    }

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        self.mention(call.method.to_string());
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        for argument in arguments(&called.tokens) {
            self.count_captures(&argument);
            self.visit_expr(&argument);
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
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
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

fn mentions<'a>(trees: impl Iterator<Item = &'a Parsed<'a>>) -> BTreeMap<String, usize> {
    let mut mentions = Mentions::default();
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
    let product = mentions(parsed.iter().filter(|tree| !tree.source.test() && !tree.source.support()));
    let all = mentions(parsed.iter());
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
