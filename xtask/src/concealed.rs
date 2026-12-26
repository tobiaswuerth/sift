use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Ident, Item, Macro};

use crate::imports::{Renames, Resolver, segments};
use crate::macros::{every, inside};
use crate::sources::Source;
use crate::syntax::{Parsed, dense, line};

pub const CONDITION: &str = "code is compiled on every platform, or on one named: windows, unix";
pub const UNSAFE: &str = "the one unsafe block starts processes on Windows: nothing else needs one";
pub const RAW: &str = "a raw name that is no keyword is only another spelling: write the name plainly";
pub const CONCEALED: &str = "what stands inside a macro is seen by few checks: write attributes and items outside it, \
                             and pass the value in";
pub const CLOSED: &str = "no check can read what stands inside this macro: write the code out, or teach \
                          xtask/src/macros.rs its form";
pub const START: &str = "crates/start/src/launch.rs";
const PLATFORMS: &[&str] = &["windows", "unix", "not(windows)", "not(unix)"];
const ASKED_BY_TESTS: &str = "mail_parser_checked_str";
const RAW_MARK: &str = "r#";
const ASKING: &str = "cfg";
const DEFINING: &str = "macro_rules";

#[must_use]
pub fn platform(tokens: &TokenStream) -> bool {
    PLATFORMS.contains(&dense(&tokens.to_string()).as_str())
}

pub struct Said {
    pub line: usize,
    pub text: String,
}

impl Said {
    #[must_use]
    pub fn at(source: &Source, line: usize, what: &str, said: &str) -> Self {
        Self { line, text: format!("{}:{line}: {what}: {said}", source.path) }
    }
}

struct Conceals<'s> {
    source: &'s Source,
    resolver: Resolver<'s>,
    within: usize,
    found: Vec<Said>,
}

impl Conceals<'_> {
    fn note(&mut self, line: usize, what: &str, said: &str) {
        self.found.push(Said::at(self.source, line, what, said));
    }

    fn asks(&self, tokens: &TokenStream) -> bool {
        platform(tokens) || (self.source.test() && dense(&tokens.to_string()) == ASKED_BY_TESTS)
    }

    fn refuse_raw(&mut self, tokens: TokenStream) {
        every(tokens, &mut |token| {
            let TokenTree::Ident(name) = token else { return };
            let spelled = name.to_string();
            if spelled.strip_prefix(RAW_MARK).is_some_and(|word| syn::parse_str::<Ident>(word).is_ok()) {
                self.note(line(name.span()), &spelled, RAW);
            }
        });
    }

    fn refuse_marks(&mut self, tokens: TokenStream) {
        let mut marked = None;
        every(tokens, &mut |token| {
            if let (TokenTree::Group(group), Some(at)) = (token, marked) {
                let name = group.stream().into_iter().next().map_or_else(String::new, |name| name.to_string());
                self.note(at, &format!("#[{name}]"), CONCEALED);
            }
            if matches!(token, TokenTree::Ident(name) if name == "unsafe") && self.source.path != START {
                self.note(line(token.span()), "unsafe", UNSAFE);
            }
            marked = matches!(token, TokenTree::Punct(mark) if mark.as_char() == '#').then(|| line(token.span()));
        });
    }
}

impl<'a> Visit<'a> for Conceals<'_> {
    fn visit_macro(&mut self, called: &'a Macro) {
        let at = line(called.bang_token.span);
        let name = segments(&called.path).join("::");
        let resolved = self.resolver.resolved(&called.path);
        let asking = resolved.iter().any(|path| path.rsplit("::").next() == Some(ASKING));
        if asking && !self.asks(&called.tokens) {
            self.note(at, "cfg!", CONDITION);
        }
        if self.within == 0 {
            self.refuse_marks(called.tokens.clone());
        }
        let Some(inside) = inside(called) else {
            if name != DEFINING {
                self.note(at, &format!("{name}!"), CLOSED);
            }
            return;
        };
        self.within = self.within.saturating_add(1);
        inside.visit(self);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_item(&mut self, item: &'a Item) {
        if self.within > 0 {
            self.note(line(item.span()), "an item", CONCEALED);
        }
        visit::visit_item(self, item);
    }
}

#[must_use]
pub fn concealed(tree: &Parsed<'_>, renames: &Renames) -> Vec<Said> {
    let resolver = Resolver::of(tree, renames);
    let mut conceals = Conceals { source: tree.source, resolver, within: 0, found: Vec::new() };
    if tree.source.lines.iter().any(|line| line.contains(RAW_MARK)) {
        conceals.refuse_raw(tree.file.to_token_stream());
    }
    conceals.visit_file(&tree.file);
    conceals.found
}
