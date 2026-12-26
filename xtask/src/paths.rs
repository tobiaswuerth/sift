use syn::visit::{self, Visit};
use syn::{Attribute, ExprMethodCall, ExprPath, ItemUse, Macro, Path, QSelf, Type, TypePath};

use crate::bans::{Ban, OWNERS, Scope, applies, scoped};
use crate::imports::{Imported, Renames, Resolver, canonical, imports, segments};
use crate::macros::{attributed, nested, walk};
use crate::syntax::{Parsed, line};

const ANY_PATH: &str = "std::path::Path";
const OWNED_PATH: &str = "std::path::PathBuf";
const PATH_ASKED: &[&str] = &[
    "canonicalize",
    "exists",
    "is_dir",
    "is_file",
    "is_symlink",
    "metadata",
    "read_dir",
    "read_link",
    "symlink_metadata",
    "try_exists",
];
const CLOCK_ASKED: &str = "elapsed";
const WALL_CLOCK: &str = "std::time::SystemTime";

pub const GLOB: &str = "a glob import hides where a name comes from: import each name";

#[must_use]
pub fn path_line(path: &Path) -> usize {
    path.segments.first().map_or(0, |first| line(first.ident.span()))
}

pub struct Reference {
    pub path: String,
    pub line: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sought {
    Everything,
    Macros,
}

struct Referrer<'r> {
    resolver: &'r Resolver<'r>,
    sought: Sought,
    found: Vec<Reference>,
}

impl Referrer<'_> {
    fn refer(&mut self, paths: Vec<String>, line: usize) {
        self.found.extend(paths.into_iter().map(|path| Reference { path: path.replace(OWNED_PATH, ANY_PATH), line }));
    }

    fn refer_through(&mut self, owner: Option<&QSelf>, path: &Path) {
        let Some(QSelf { ty, position: 0, .. }) = owner else { return };
        let Type::Path(named) = ty.as_ref() else { return };
        let spelled = [segments(&named.path), segments(path)].concat();
        self.refer(self.resolver.meant(&spelled), path_line(path));
    }
}

impl<'a> Visit<'a> for Referrer<'_> {
    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item) {
            self.refer(self.resolver.meant(&imported.path), imported.line);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'a ExprMethodCall) {
        let name = call.method.to_string();
        let owner = if name == CLOCK_ASKED { WALL_CLOCK } else { ANY_PATH };
        let asks = name == CLOCK_ASKED || PATH_ASKED.contains(&name.as_str());
        if asks && call.args.is_empty() && self.sought == Sought::Everything {
            self.refer(vec![format!("{owner}::{name}")], line(call.method.span()));
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_path(&mut self, spelled: &'a ExprPath) {
        self.refer_through(spelled.qself.as_ref(), &spelled.path);
        visit::visit_expr_path(self, spelled);
    }

    fn visit_type_path(&mut self, spelled: &'a TypePath) {
        self.refer_through(spelled.qself.as_ref(), &spelled.path);
        visit::visit_type_path(self, spelled);
    }

    fn visit_path(&mut self, path: &'a Path) {
        if self.sought == Sought::Macros {
            return;
        }
        self.refer(self.resolver.resolved(path), path_line(path));
        visit::visit_path(self, path);
    }

    fn visit_attribute(&mut self, attribute: &'a Attribute) {
        let named = if self.sought == Sought::Everything { attributed(attribute) } else { Vec::new() };
        for path in named {
            self.refer(self.resolver.meant(&path), line(attribute.pound_token.span));
        }
        visit::visit_attribute(self, attribute);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        let named = self.resolver.resolved(&called.path).into_iter().map(|path| format!("{path}!"));
        self.refer(named.collect(), line(called.bang_token.span));
        if self.sought == Sought::Macros {
            for one in nested(called.tokens.clone()) {
                let inner = self.resolver.meant(&[one.name]).into_iter().map(|path| format!("{path}!"));
                self.refer(inner.collect(), one.line);
            }
            return;
        }
        walk(self, called);
    }
}

#[must_use]
pub fn references(parsed: &Parsed<'_>, renames: &Renames) -> Vec<Reference> {
    referred(parsed, renames, Sought::Everything)
}

fn referred(parsed: &Parsed<'_>, renames: &Renames, sought: Sought) -> Vec<Reference> {
    let resolver = Resolver::of(parsed, renames);
    let mut referrer = Referrer { resolver: &resolver, sought, found: Vec::new() };
    referrer.visit_file(&parsed.file);
    referrer.found
}

fn matched(reference: &str, ban: &Ban) -> bool {
    if ban.pattern.ends_with('!') {
        return reference.rsplit("::").next() == Some(ban.pattern);
    }
    reference.strip_prefix(ban.pattern).is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], bans: &[Ban], scope: Scope) -> Vec<String> {
    let renames = Renames::of(parsed);
    let macros = bans.iter().all(|ban| ban.pattern.ends_with('!'));
    let sought = if macros { Sought::Macros } else { Sought::Everything };
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| scoped(tree.source, scope)) {
        let applying: Vec<&Ban> = bans.iter().filter(|ban| applies(ban, &tree.source.path)).collect();
        for reference in referred(tree, &renames, sought) {
            for ban in applying.iter().filter(|ban| matched(&reference.path, ban)) {
                let instead = ban.instead.replace(OWNERS, &ban.owners.join(", "));
                found.push(format!("{}:{}: {}: {instead}", tree.source.path, reference.line, reference.path));
            }
        }
    }
    found
}

struct Globs<'a> {
    path: &'a str,
    found: Vec<String>,
}

impl<'a> Visit<'a> for Globs<'_> {
    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item).into_iter().filter(Imported::glob) {
            let named = canonical(&imported.path);
            self.found.push(format!("{}:{}: {named}*: {GLOB}", self.path, imported.line));
        }
    }
}

#[must_use]
pub fn globs(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed {
        let mut globs = Globs { path: &tree.source.path, found: Vec::new() };
        globs.visit_file(&tree.file);
        found.append(&mut globs.found);
    }
    found
}
