use std::collections::BTreeSet;

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprPath, ItemConst, ItemStatic, Lit, Local, Macro, Pat};

use crate::bans::{Scope, owned, scoped};
use crate::imports::{Renames, Resolver};
use crate::macros::{every, seen, walk};
use crate::paths::path_line;
use crate::syntax::{Parsed, line};

pub const APART: &str = "a test runs git through the helper of its test program, which keeps from it which repository \
                         the commit is in";
pub const REACH: &str = "a test reaches only temporary folders of its own and the fakes of the test kit";
pub const HOMED: &str =
    "a test points a program at a home only through sift_testkit::homes, which keeps it in a temporary folder";
const HOMES: &[&str] = &["crates/testkit/src/homes.rs"];
const GIT_HELPER: &[&str] = &["xtask/tests/suite/main.rs"];
const GIT: &[&str] = &["git", "git.exe", "git.cmd", "git.bat", "git.com"];
const STARTERS: &[&str] = &["Command::new", "children::program"];
const PRODUCT_TESTS: &str = "crates/";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spelling {
    Somewhere,
    Whole,
    Beginning,
    Name,
}

struct Reach {
    pattern: &'static str,
    spelling: Spelling,
    owners: &'static [&'static str],
    instead: &'static str,
}

impl Reach {
    fn named(&self, word: &Word) -> bool {
        let text = word.text.as_str();
        match self.spelling {
            Spelling::Somewhere => word.raised.contains(self.pattern),
            Spelling::Whole => word.quoted && text == self.pattern,
            Spelling::Beginning => word.quoted && text.starts_with(self.pattern),
            Spelling::Name => !word.quoted && text == self.pattern,
        }
    }
}

const REACHES: &[Reach] = &[
    Reach { pattern: "APPDATA", spelling: Spelling::Somewhere, owners: HOMES, instead: HOMED },
    Reach { pattern: "USERPROFILE", spelling: Spelling::Somewhere, owners: HOMES, instead: HOMED },
    Reach { pattern: "XDG_", spelling: Spelling::Somewhere, owners: HOMES, instead: HOMED },
    Reach { pattern: "SIFT4_HOME", spelling: Spelling::Somewhere, owners: HOMES, instead: HOMED },
    Reach { pattern: "HOME", spelling: Spelling::Whole, owners: HOMES, instead: HOMED },
    Reach { pattern: "env_clear", spelling: Spelling::Name, owners: HOMES, instead: HOMED },
    Reach { pattern: "env_remove", spelling: Spelling::Name, owners: HOMES, instead: HOMED },
    Reach { pattern: "home_dir", spelling: Spelling::Name, owners: &[], instead: REACH },
    Reach { pattern: "temp_dir", spelling: Spelling::Name, owners: &[], instead: REACH },
    Reach { pattern: "/home/", spelling: Spelling::Beginning, owners: &[], instead: REACH },
    Reach { pattern: "/Users/", spelling: Spelling::Beginning, owners: &[], instead: REACH },
    Reach { pattern: "/mnt/", spelling: Spelling::Beginning, owners: &[], instead: REACH },
];

struct Word {
    text: String,
    raised: String,
    line: usize,
    quoted: bool,
}

fn quoted(literal: &Lit) -> Option<String> {
    match literal {
        Lit::Str(text) => Some(text.value()),
        Lit::ByteStr(bytes) => String::from_utf8(bytes.value()).ok(),
        Lit::CStr(text) => text.value().into_string().ok(),
        Lit::Byte(_) | Lit::Char(_) | Lit::Int(_) | Lit::Float(_) | Lit::Bool(_) | Lit::Verbatim(_) | _ => None,
    }
}

fn words(tokens: TokenStream) -> Vec<Word> {
    let mut found = Vec::new();
    every(tokens, &mut |token| {
        let line = line(token.span());
        match token {
            TokenTree::Ident(name) => {
                let text = name.to_string();
                found.push(Word { raised: text.to_ascii_uppercase(), text, line, quoted: false });
            }
            TokenTree::Literal(literal) => {
                found.extend(quoted(&Lit::new(literal.clone())).map(|text| Word {
                    raised: text.to_ascii_uppercase(),
                    text,
                    line,
                    quoted: true,
                }));
            }
            TokenTree::Group(_) | TokenTree::Punct(_) => {}
        }
    });
    found
}

fn machine(word: &Word) -> Option<&'static str> {
    let mut letters = word.text.chars();
    match [letters.next(), letters.next(), letters.next()] {
        [Some(letter), Some(':'), Some('/' | '\\')] if letter.is_ascii_alphabetic() => Some("a drive letter"),
        [Some('\\'), Some('\\'), Some(letter)] if letter.is_ascii_alphanumeric() => Some("a share"),
        _ => None,
    }
}

fn reached(tree: &Parsed<'_>) -> Vec<String> {
    let path = &tree.source.path;
    let mut found = Vec::new();
    for word in words(tree.file.to_token_stream()) {
        let reaches = REACHES.iter().filter(|reach| reach.named(&word) && !owned(reach.owners, path));
        found.extend(reaches.map(|reach| format!("{path}:{}: {}: {}", word.line, reach.pattern, reach.instead)));
        let named = machine(&word).filter(|_| word.quoted);
        found.extend(named.map(|what| format!("{path}:{}: {what}: {REACH}", word.line)));
    }
    found
}

fn names_git(text: &str) -> bool {
    let name = text.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    GIT.contains(&name.as_str())
}

#[derive(Default)]
struct Wording {
    git: bool,
    names: BTreeSet<String>,
}

impl Wording {
    fn of(value: &Expr) -> Self {
        seen(|spoken: &mut Self| spoken.visit_expr(value))
    }

    fn git(&self, bound: &BTreeSet<String>) -> bool {
        self.git || self.names.iter().any(|name| bound.contains(name))
    }
}

impl<'a> Visit<'a> for Wording {
    fn visit_lit(&mut self, literal: &'a Lit) {
        self.git |= quoted(literal).is_some_and(|text| names_git(&text));
    }

    fn visit_expr_path(&mut self, named: &'a ExprPath) {
        self.names.extend(named.path.segments.last().map(|last| last.ident.to_string()));
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}

struct Bound {
    names: BTreeSet<String>,
    locals: bool,
}

impl Bound {
    fn bind(&mut self, name: String, value: &Expr) {
        if Wording::of(value).git(&self.names) {
            self.names.insert(name);
        }
    }
}

impl<'a> Visit<'a> for Bound {
    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.bind(item.ident.to_string(), &item.expr);
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.bind(item.ident.to_string(), &item.expr);
    }

    fn visit_local(&mut self, local: &'a Local) {
        let pattern = if let Pat::Type(typed) = &local.pat { typed.pat.as_ref() } else { &local.pat };
        if let (Pat::Ident(named), Some(value), true) = (pattern, &local.init, self.locals) {
            self.bind(named.ident.to_string(), &value.expr);
        }
        visit::visit_local(self, local);
    }
}

struct Starts<'r> {
    resolver: Resolver<'r>,
    bound: &'r BTreeSet<String>,
    lines: Vec<usize>,
}

impl Starts<'_> {
    fn starter(&self, called: &Expr) -> Option<usize> {
        let Expr::Path(named) = called else { return None };
        let resolved = self.resolver.resolved(&named.path);
        let starts = resolved.iter().any(|path| STARTERS.iter().any(|starter| path.ends_with(starter)));
        starts.then(|| path_line(&named.path))
    }
}

impl<'a> Visit<'a> for Starts<'_> {
    fn visit_expr_call(&mut self, call: &'a ExprCall) {
        let named = call.args.first().is_some_and(|program| Wording::of(program).git(self.bound));
        self.lines.extend(self.starter(&call.func).filter(|_| named));
        visit::visit_expr_call(self, call);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}

fn started(tree: &Parsed<'_>, renames: &Renames, bound: &BTreeSet<String>) -> Vec<String> {
    let mut starts = Starts { resolver: Resolver::of(tree, renames), bound, lines: Vec::new() };
    starts.visit_file(&tree.file);
    starts.lines.iter().map(|at| format!("{}:{at}: git: {APART}", tree.source.path)).collect()
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let trials: Vec<&Parsed<'_>> = parsed.iter().filter(|tree| scoped(tree.source, Scope::Trials)).collect();
    let renames = Renames::of(parsed);
    let mut shared = Bound { names: BTreeSet::new(), locals: false };
    for tree in &trials {
        shared.visit_file(&tree.file);
    }
    let mut found = Vec::new();
    for tree in trials {
        if tree.source.path.starts_with(PRODUCT_TESTS) {
            found.extend(reached(tree));
        }
        let named =
            !shared.names.is_empty() || tree.source.lines.iter().any(|line| line.to_lowercase().contains("git"));
        if named && !owned(GIT_HELPER, &tree.source.path) {
            let mut bound = Bound { names: shared.names.clone(), locals: true };
            bound.visit_file(&tree.file);
            found.extend(started(tree, &renames, &bound.names));
        }
    }
    found
}
