use std::collections::BTreeMap;

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{ItemConst, ItemEnum, ItemStatic, ItemStruct, ItemTrait, ItemType, ItemUnion};

use crate::allowed::Allowed;
use crate::seal::hashed;
use crate::syntax::{Parsed, dense, keyed, last_line, line};

pub const LAPSED: &str = "the code this entry speaks about changed: read its reason against the code as it is now, \
                          then set its hash in the list to";

struct Spanning {
    name: String,
    first: usize,
    last: usize,
}

#[derive(Default)]
struct Items {
    found: Vec<Spanning>,
}

impl Items {
    fn note(&mut self, name: String, item: &impl Spanned) {
        let span = item.span();
        self.found.push(Spanning { name, first: line(span).saturating_sub(1), last: last_line(span) });
    }
}

impl<'a> Visit<'a> for Items {
    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.note(item.ident.to_string(), item);
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.note(item.ident.to_string(), item);
        visit::visit_item_enum(self, item);
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.note(item.ident.to_string(), item);
        visit::visit_item_static(self, item);
    }

    fn visit_item_union(&mut self, item: &'a ItemUnion) {
        self.note(item.ident.to_string(), item);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.note(item.ident.to_string(), item);
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.note(item.ident.to_string(), item);
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.note(item.ident.to_string(), item);
    }
}

fn texts(parsed: &[Parsed<'_>]) -> BTreeMap<String, String> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    for tree in parsed {
        let path = tree.source.path.as_str();
        let mut hold = |name: &str, text: &str| found.entry(format!("{path} {name}")).or_default().push_str(text);
        for keyed in keyed(tree, " ") {
            hold(&keyed.function.titled(), &keyed.text);
            if !keyed.function.owner.is_empty() {
                hold(&keyed.function.owner, &keyed.text);
            }
        }
        let mut items = Items::default();
        items.visit_file(&tree.file);
        for item in items.found {
            hold(&item.name, &dense(&tree.source.lines.get(item.first..item.last).unwrap_or_default().concat()));
        }
        found.insert(path.to_owned(), dense(&tree.source.lines.concat()));
    }
    found
}

#[must_use]
pub fn hashes(parsed: &[Parsed<'_>]) -> BTreeMap<String, String> {
    texts(parsed).into_iter().map(|(place, text)| (place, hashed(text.as_bytes()))).collect()
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], lists: &[&[Allowed]]) -> Vec<String> {
    let current = hashes(parsed);
    let mut found = Vec::new();
    for entry in lists.iter().flat_map(|list| list.iter()) {
        let Some(hash) = current.get(entry.place).filter(|hash| hash.as_str() != entry.hash) else { continue };
        found.push(format!("{} {}: {LAPSED} {hash}", entry.place, entry.kind));
    }
    found
}
