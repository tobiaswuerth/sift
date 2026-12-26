use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::Path;

use syn::visit::{self, Visit};
use syn::{
    Field, ImplItemConst, ImplItemFn, ItemConst, ItemEnum, ItemFn, ItemMod, ItemStatic, ItemStruct, ItemTrait,
    ItemType, TraitItemFn, Variant,
};

use crate::files::{RUST_FILE, present};
use crate::layout::FENCES;
use crate::seal::within;
use crate::syntax::Parsed;

pub const UNNAMED: &str = "names nothing in the code or the repository: correct the doc or the name, or write a name of \
                           others without backticks";
pub const UNREAD_DOCUMENT: &str = "a document the gate cannot read leaves its names unchecked: make it readable";
const DOCUMENTS: &[&str] = &["AGENTS.md", "README.md"];
const OURS: &[&str] = &["sift_", "crate::"];
const BEYOND_OURS: &[&str] = &["std::", "core::", "alloc::"];
const FOLDERS: &[&str] = &["crates/", "xtask/", "docs/", "proof/", "hooks/", ".cargo/", ".config/", ".claude/"];
const ROOT_FILES: &[&str] =
    &["Cargo.toml", "Cargo.lock", "clippy.toml", "deny.toml", "rustfmt.toml", "rust-toolchain.toml"];
const PAGES: &str = "docs/";
const TOML: &str = ".toml";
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

struct Span {
    line: usize,
    text: String,
}

fn spans(document: &str) -> Vec<Span> {
    let mut found = Vec::new();
    let mut open: Option<Span> = None;
    let mut fenced = false;
    for (number, line) in (1_usize..).zip(document.lines()) {
        let fence = FENCES.iter().any(|fence| line.trim_start().starts_with(fence));
        fenced ^= fence;
        if fence || fenced || line.trim().is_empty() {
            open = None;
            continue;
        }
        if let Some(span) = &mut open {
            span.text.push(' ');
        }
        for (passed, piece) in line.split('`').enumerate() {
            if passed > 0 {
                let closed = open.take();
                open = closed.is_none().then(|| Span { line: number, text: String::new() });
                found.extend(closed);
            }
            if let Some(span) = &mut open {
                span.text.push_str(piece);
            }
        }
    }
    found
}

fn identifier(text: &str) -> bool {
    text.chars().all(|letter| letter.is_alphanumeric() || letter == '_')
}

fn sourced(text: &str) -> Option<&str> {
    let file = text.split(':').next().unwrap_or(text);
    file.strip_suffix(RUST_FILE).filter(|stem| !stem.is_empty() && identifier(stem))
}

fn camel(text: &str) -> bool {
    text.starts_with(|letter: char| letter.is_ascii_uppercase()) && text.chars().any(char::is_lowercase)
}

fn ignored(root: &Path) -> Vec<String> {
    let listed = fs::read_to_string(root.join(IGNORES)).unwrap_or_default();
    listed.lines().map(|line| line.trim().trim_matches('/').to_owned()).collect()
}

struct Repository<'a> {
    files: &'a [String],
    folders: BTreeSet<&'a str>,
    ignored: Vec<String>,
    defined: BTreeSet<String>,
    words: HashSet<&'a str>,
}

impl Repository<'_> {
    fn path_like(&self, text: &str) -> bool {
        let within = text.split_once('/').is_some_and(|(folder, _)| self.folders.contains(folder));
        within
            || sourced(text).is_some()
            || FOLDERS.iter().any(|folder| text.starts_with(folder))
            || [ROOT_FILES, DOCUMENTS].concat().contains(&text)
    }

    fn names(&self, file: &str) -> bool {
        self.files.iter().any(|held| held.rsplit('/').next() == Some(file))
    }

    fn holds(&self, place: &str) -> bool {
        self.files.iter().any(|file| within(file, place))
    }

    fn leaves_out(&self, place: &str) -> bool {
        self.ignored.iter().any(|ignored| within(place, ignored) && !self.holds(ignored))
    }
}

fn placed(text: &str, repository: &Repository<'_>) -> bool {
    let written = text.split(':').next().unwrap_or(text);
    let parts: Vec<&str> = written.split('/').filter(|part| !matches!(*part, "" | ".")).collect();
    let place = parts.join("/");
    let named = sourced(text).is_some() && repository.names(&place);
    place.contains(['*', '<']) || repository.holds(&place) || repository.leaves_out(&place) || named
}

fn qualified(path: &str, repository: &Repository<'_>) -> bool {
    let begins = |starts: &[&str]| starts.iter().any(|start| path.starts_with(start));
    if begins(OURS) {
        let last = path.rsplit("::").next().unwrap_or_default();
        return !identifier(last) || repository.defined.contains(last);
    }
    begins(BEYOND_OURS) || path.split("::").all(|part| !identifier(part) || repository.words.contains(part))
}

fn known(text: &str, repository: &Repository<'_>) -> bool {
    if repository.path_like(text) {
        return placed(text, repository);
    }
    let bare = text.strip_suffix("()").unwrap_or(text);
    if bare.contains("::") {
        return qualified(bare, repository);
    }
    if bare.is_empty() || !bare.is_ascii() || !identifier(bare) {
        return true;
    }
    if bare.contains('_') || bare != text {
        return repository.words.contains(bare);
    }
    !camel(bare) || repository.defined.contains(bare)
}

fn unknown<'s>(span: &'s Span, repository: &Repository<'_>) -> Vec<&'s str> {
    let words: Vec<&str> = span.text.split_whitespace().collect();
    if let [name] = words.as_slice() {
        return if known(name, repository) { Vec::new() } else { vec![name] };
    }
    let told = |word: &str| (identifier(word) && camel(word)) || known(word, repository);
    let trimmed =
        words.into_iter().map(|word| word.trim_matches(|mark: char| mark.is_ascii_punctuation() && mark != '_'));
    trimmed.filter(|word| !told(word)).collect()
}

fn document(path: &str) -> bool {
    let marked = Path::new(path).extension().is_some_and(|ending| ending.eq_ignore_ascii_case("md"));
    DOCUMENTS.contains(&path) || (path.starts_with(PAGES) && marked)
}

fn listed(root: &Path) -> io::Result<Vec<String>> {
    let mut files = present(root)?;
    files.retain(|path| root.join(path).is_file());
    files.sort();
    Ok(files)
}

fn settings(root: &Path, files: &[String]) -> io::Result<Vec<String>> {
    files.iter().filter(|file| file.ends_with(TOML)).map(|file| fs::read_to_string(root.join(file))).collect()
}

#[must_use]
pub fn faults(root: &Path, parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut defined = Names::default();
    for tree in parsed {
        defined.visit_file(&tree.file);
    }
    let files = match listed(root) {
        Ok(files) => files,
        Err(error) => return vec![format!("docs: {error}: {UNREAD_DOCUMENT}")],
    };
    let settings = match settings(root, &files) {
        Ok(settings) => settings,
        Err(error) => return vec![format!("docs: {error}: {UNREAD_DOCUMENT}")],
    };
    let lines = parsed.iter().flat_map(|tree| &tree.source.lines).chain(&settings);
    let repository = Repository {
        files: &files,
        folders: files.iter().filter_map(|file| Some(file.split_once('/')?.0)).collect(),
        ignored: ignored(root),
        defined: defined.0,
        words: lines.flat_map(|line| line.split(|letter: char| !letter.is_alphanumeric() && letter != '_')).collect(),
    };
    let mut found = Vec::new();
    for document in repository.files.iter().filter(|path| document(path)) {
        let text = match fs::read_to_string(root.join(document)) {
            Ok(text) => text,
            Err(error) => {
                found.push(format!("{document}: {error}: {UNREAD_DOCUMENT}"));
                continue;
            }
        };
        for span in spans(&text) {
            let unknown = unknown(&span, &repository).into_iter();
            found.extend(unknown.map(|name| format!("{document}:{}: `{name}` {UNNAMED}", span.line)));
        }
    }
    found
}
