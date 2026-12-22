use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use syn::visit::{self, Visit};
use syn::{
    Field, ImplItemConst, ImplItemFn, ItemConst, ItemEnum, ItemFn, ItemMod, ItemStatic, ItemStruct, ItemTrait,
    ItemType, TraitItemFn, Variant,
};

use crate::seal::within;
use crate::syntax::Parsed;

pub const UNNAMED: &str = "names nothing in the code or the repository: correct the doc or the name";
pub const UNREAD_DOCUMENT: &str = "a document the gate cannot read leaves its names unchecked: make it readable";
const DOCUMENTS: &[&str] = &["AGENTS.md", "README.md"];
const OURS: &[&str] = &["sift_", "crate::"];
const FOLDERS: &[&str] = &["crates/", "xtask/", "docs/", "proof/", "hooks/", ".cargo/", ".config/", ".claude/"];
const ROOT_FILES: &[&str] =
    &["Cargo.toml", "Cargo.lock", "clippy.toml", "deny.toml", "rustfmt.toml", "rust-toolchain.toml"];
const IGNORES: &str = ".gitignore";

#[derive(Default)]
struct Names(BTreeSet<String>);

impl Names {
    fn add(&mut self, name: &impl ToString) {
        self.0.insert(name.to_string());
    }
}

impl<'a> Visit<'a> for Names {
    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.add(&item.sig.ident);
        visit::visit_item_fn(self, item);
    }

    fn visit_impl_item_fn(&mut self, item: &'a ImplItemFn) {
        self.add(&item.sig.ident);
        visit::visit_impl_item_fn(self, item);
    }

    fn visit_trait_item_fn(&mut self, item: &'a TraitItemFn) {
        self.add(&item.sig.ident);
        visit::visit_trait_item_fn(self, item);
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.add(&item.ident);
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.add(&item.ident);
        visit::visit_item_enum(self, item);
    }

    fn visit_variant(&mut self, item: &'a Variant) {
        self.add(&item.ident);
        visit::visit_variant(self, item);
    }

    fn visit_field(&mut self, item: &'a Field) {
        if let Some(name) = &item.ident {
            self.add(name);
        }
        visit::visit_field(self, item);
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.add(&item.ident);
        visit::visit_item_trait(self, item);
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.add(&item.ident);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.add(&item.ident);
    }

    fn visit_impl_item_const(&mut self, item: &'a ImplItemConst) {
        self.add(&item.ident);
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.add(&item.ident);
    }

    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        self.add(&item.ident);
        visit::visit_item_mod(self, item);
    }
}

fn spans(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

fn identifier(text: &str) -> bool {
    text.chars().all(|letter| letter.is_alphanumeric() || letter == '_')
}

fn camel(text: &str) -> bool {
    text.starts_with(|letter: char| letter.is_ascii_uppercase()) && text.chars().any(char::is_lowercase)
}

fn path_like(text: &str) -> bool {
    FOLDERS.iter().any(|folder| text.starts_with(folder)) || ROOT_FILES.contains(&text) || DOCUMENTS.contains(&text)
}

fn held_exactly(root: &Path, plain: &str) -> bool {
    let mut at = root.to_path_buf();
    for part in plain.split('/').filter(|part| !part.is_empty() && *part != ".") {
        let listed = fs::read_dir(&at).into_iter().flatten().flatten();
        if !listed.into_iter().any(|entry| entry.file_name().to_string_lossy() == part) {
            return false;
        }
        at.push(part);
    }
    true
}

fn ignored(root: &Path) -> Vec<String> {
    let listed = fs::read_to_string(root.join(IGNORES)).unwrap_or_default();
    listed.lines().map(|line| line.trim().trim_matches('/').to_owned()).collect()
}

struct Repository<'a> {
    root: &'a Path,
    ignored: Vec<String>,
    defined: BTreeSet<String>,
}

fn known(text: &str, repository: &Repository<'_>) -> bool {
    let defined = &repository.defined;
    if path_like(text) {
        let plain = text.split(':').next().unwrap_or(text).trim_end_matches('/');
        let left_out = repository.ignored.iter().any(|place| within(plain, place));
        return left_out || plain.contains(['*', '<']) || held_exactly(repository.root, plain);
    }
    if let Some((_, last)) = text.rsplit_once("::") {
        let ours = OURS.iter().any(|start| text.starts_with(start));
        return !ours || !identifier(last) || defined.contains(last);
    }
    let named = text.is_ascii() && identifier(text) && camel(text);
    !named || defined.contains(text)
}

fn documents(root: &Path) -> std::io::Result<Vec<String>> {
    let mut found: Vec<String> = DOCUMENTS.iter().map(|name| (*name).to_owned()).collect();
    let listed = match fs::read_dir(root.join("docs")) {
        Ok(listed) => listed.collect::<std::io::Result<Vec<_>>>()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    let markdown = listed.iter().filter(|entry| entry.path().extension().is_some_and(|extension| extension == "md"));
    found.extend(markdown.map(|entry| format!("docs/{}", entry.file_name().to_string_lossy())));
    found.sort();
    Ok(found)
}

#[must_use]
pub fn faults(root: &Path, parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut defined = Names::default();
    for tree in parsed {
        defined.visit_file(&tree.file);
    }
    let repository = Repository { root, ignored: ignored(root), defined: defined.0 };
    let mut found = Vec::new();
    let listed = match documents(root) {
        Ok(listed) => listed,
        Err(error) => return vec![format!("docs: {error}: {UNREAD_DOCUMENT}")],
    };
    for document in listed {
        let text = match fs::read_to_string(root.join(&document)) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                found.push(format!("{document}: {error}: {UNREAD_DOCUMENT}"));
                continue;
            }
        };
        for (number, line) in (1_usize..).zip(text.lines()) {
            let unknown = spans(line).into_iter().filter(|span| !span.contains(' ') && !known(span, &repository));
            found.extend(unknown.map(|span| format!("{document}:{number}: `{span}` {UNNAMED}")));
        }
    }
    found
}
