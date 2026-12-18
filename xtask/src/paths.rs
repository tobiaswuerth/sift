use std::collections::BTreeMap;

use proc_macro2::{TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, File, Ident, ItemUse, Macro, Path, Token, UseTree};

use crate::bans::{Ban, Scope, applies, scoped};
use crate::syntax::{Parsed, line};

pub const GLOB: &str = "a glob import hides where a name comes from: import each name";
const SEPARATOR: &str = "::";

pub struct Imported {
    pub path: Vec<String>,
    pub alias: String,
    pub line: usize,
}

impl Imported {
    #[must_use]
    pub const fn glob(&self) -> bool {
        self.alias.is_empty()
    }
}

pub fn flatten(tree: &UseTree, prefix: &mut Vec<String>, into: &mut Vec<Imported>) {
    let joined = |head: &[String], last: &Ident| head.iter().cloned().chain([last.to_string()]).collect();
    match tree {
        UseTree::Path(path) => {
            let kept = prefix.len();
            prefix.push(path.ident.to_string());
            flatten(&path.tree, prefix, into);
            prefix.truncate(kept);
        }
        UseTree::Name(name) => {
            let at = line(name.ident.span());
            into.push(Imported { path: joined(prefix, &name.ident), alias: name.ident.to_string(), line: at });
        }
        UseTree::Rename(renamed) => {
            let at = line(renamed.ident.span());
            into.push(Imported { path: joined(prefix, &renamed.ident), alias: renamed.rename.to_string(), line: at });
        }
        UseTree::Glob(glob) => {
            into.push(Imported { path: prefix.clone(), alias: String::new(), line: line(glob.star_token.span) });
        }
        UseTree::Group(group) => group.items.iter().for_each(|item| flatten(item, prefix, into)),
    }
}

#[must_use]
pub fn imports(item: &ItemUse) -> Vec<Imported> {
    let mut found = Vec::new();
    flatten(&item.tree, &mut Vec::new(), &mut found);
    for imported in &mut found {
        if imported.path.last().is_some_and(|last| last == "self") {
            imported.path.pop();
        }
        if imported.alias == "self" {
            imported.alias = imported.path.last().cloned().unwrap_or_default();
        }
    }
    found
}

fn canonical(path: &str) -> String {
    ["core::", "alloc::"]
        .iter()
        .find_map(|prefix| path.strip_prefix(prefix))
        .map_or_else(|| path.to_owned(), |rest| format!("std::{rest}"))
}

#[derive(Default)]
struct Aliases {
    named: BTreeMap<String, String>,
}

impl<'a> Visit<'a> for Aliases {
    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item).into_iter().filter(|imported| !imported.glob()) {
            self.named.insert(imported.alias, imported.path.join(SEPARATOR));
        }
    }
}

pub struct Resolver {
    aliases: BTreeMap<String, String>,
}

impl Resolver {
    #[must_use]
    pub fn of(file: &File) -> Self {
        let mut aliases = Aliases::default();
        aliases.visit_file(file);
        Self { aliases: aliases.named }
    }

    #[must_use]
    pub fn resolved(&self, path: &Path) -> String {
        let mut segments = path.segments.iter().map(|segment| segment.ident.to_string());
        let first = segments.next().unwrap_or_default();
        let head = if path.leading_colon.is_some() { None } else { self.aliases.get(&first).cloned() };
        let whole: Vec<String> = std::iter::once(head.unwrap_or(first)).chain(segments).collect();
        canonical(&whole.join(SEPARATOR))
    }
}

#[must_use]
pub fn path_line(path: &Path) -> usize {
    path.segments.first().map_or(0, |first| line(first.ident.span()))
}

fn pieces(tokens: &TokenStream) -> Vec<TokenStream> {
    let mut found = Vec::new();
    let mut piece = TokenStream::new();
    for token in tokens.clone() {
        if matches!(&token, TokenTree::Punct(mark) if mark.as_char() == ',') {
            found.push(std::mem::take(&mut piece));
        } else {
            piece.extend([token]);
        }
    }
    found.push(piece);
    found
}

#[must_use]
pub fn arguments(tokens: &TokenStream) -> Vec<Expr> {
    if let Ok(all) = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(tokens.clone()) {
        return all.into_iter().collect();
    }
    pieces(tokens).into_iter().filter_map(|piece| syn::parse2::<Expr>(piece).ok()).collect()
}

#[must_use]
pub fn captured(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '{' || characters.next_if_eq(&'{').is_some() {
            continue;
        }
        let mut name = String::new();
        while let Some(letter) = characters.next_if(|letter| letter.is_alphanumeric() || *letter == '_') {
            name.push(letter);
        }
        if name.starts_with(|letter: char| letter.is_alphabetic() || letter == '_') {
            found.push(name);
        }
    }
    found
}

pub struct Reference {
    pub path: String,
    pub line: usize,
}

struct Referrer<'r> {
    resolver: &'r Resolver,
    found: Vec<Reference>,
}

impl<'a> Visit<'a> for Referrer<'_> {
    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item) {
            let shown = if imported.glob() { "*" } else { "" };
            let path = canonical(&imported.path.join(SEPARATOR));
            self.found.push(Reference { path: format!("{path}{shown}"), line: imported.line });
        }
    }

    fn visit_path(&mut self, path: &'a Path) {
        self.found.push(Reference { path: self.resolver.resolved(path), line: path_line(path) });
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        let at = line(called.bang_token.span);
        self.found.push(Reference { path: format!("{}!", self.resolver.resolved(&called.path)), line: at });
        for argument in arguments(&called.tokens) {
            self.visit_expr(&argument);
        }
    }
}

#[must_use]
pub fn references(parsed: &Parsed<'_>) -> Vec<Reference> {
    let resolver = Resolver::of(&parsed.file);
    let mut referrer = Referrer { resolver: &resolver, found: Vec::new() };
    referrer.visit_file(&parsed.file);
    referrer.found
}

fn matched(reference: &str, ban: &Ban) -> bool {
    reference == ban.pattern
        || (!ban.pattern.ends_with('!') && reference.starts_with(&format!("{}{SEPARATOR}", ban.pattern)))
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], bans: &[Ban], scope: Scope) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| scoped(tree.source, scope)) {
        let applying: Vec<&Ban> = bans.iter().filter(|ban| applies(ban, &tree.source.path)).collect();
        for reference in references(tree) {
            for ban in applying.iter().filter(|ban| matched(&reference.path, ban)) {
                found.push(format!("{}:{}: {}: {}", tree.source.path, reference.line, reference.path, ban.instead));
            }
        }
    }
    found
}

#[must_use]
pub fn globs(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed {
        let globbed = references(tree).into_iter().filter(|reference| reference.path.ends_with('*'));
        found.extend(globbed.map(|glob| format!("{}:{}: {}: {GLOB}", tree.source.path, glob.line, glob.path)));
    }
    found
}
