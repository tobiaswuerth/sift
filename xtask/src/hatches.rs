use syn::visit::{self, Visit};
use syn::{Attribute, ExprUnsafe, ItemForeignMod, ItemImpl, ItemTrait, Macro, Meta, Safety, Signature};

use crate::sources::Source;
use crate::syntax::{Parsed, dense, functions, line};

pub const HATCH: &str = "a check is met, not switched off: ask the owner where one is truly wrong";
pub const CONDITION: &str = "code is compiled on every platform, or on one named: windows, unix";
pub const UNSAFE: &str = "the one unsafe block starts processes on Windows: nothing else needs one";
pub const TESTS_ONLY: &str = "a test lives under tests/";
pub const DOCUMENTED: &str = "the sources hold no comments, doc attributes included: let the code speak";
pub const STACKED: &str = "two conditions on one function compile it nowhere or under one of them: keep one cfg";
const START: &str = "crates/start/src/launch.rs";
const PERMITTED: &[&str] = &[
    "derive",
    "must_use",
    "inline",
    "repr",
    "non_exhaustive",
    "global_allocator",
    "default",
    "arg",
    "command",
    "serde",
];
const PLATFORMS: &[&str] = &["windows", "unix", "not(windows)", "not(unix)"];
const ASKED_BY_TESTS: &str = "mail_parser_checked_str";

fn platform(tokens: &proc_macro2::TokenStream) -> bool {
    PLATFORMS.contains(&dense(&tokens.to_string()).as_str())
}

struct Hatches<'s> {
    source: &'s Source,
    found: Vec<String>,
}

impl Hatches<'_> {
    fn note(&mut self, at: usize, what: &str, said: &str) {
        self.found.push(format!("{}:{at}: {what}: {said}", self.source.path));
    }

    fn commented(&self, at: usize) -> bool {
        let text = self.source.lines.get(at.saturating_sub(1)).map_or("", |text| text.trim_start());
        text.starts_with("///") || text.starts_with("//!")
    }

    fn refusal(&self, name: &str, attribute: &Attribute, at: usize) -> Option<&'static str> {
        match name {
            "doc" => (!self.commented(at)).then_some(DOCUMENTED),
            "cfg" => match &attribute.meta {
                Meta::List(list) if platform(&list.tokens) => None,
                Meta::Path(_) | Meta::List(_) | Meta::NameValue(_) => Some(CONDITION),
            },
            "test" => (!self.source.test()).then_some(TESTS_ONLY),
            "expect" => (self.source.path != START).then_some(HATCH),
            kept if PERMITTED.contains(&kept) => None,
            _ => Some(HATCH),
        }
    }

    fn asks(&self, tokens: &proc_macro2::TokenStream) -> bool {
        platform(tokens) || (self.source.test() && dense(&tokens.to_string()) == ASKED_BY_TESTS)
    }

    fn refuse_unsafe(&mut self, at: usize) {
        if self.source.path != START {
            self.note(at, "unsafe", UNSAFE);
        }
    }
}

impl<'a> Visit<'a> for Hatches<'_> {
    fn visit_attribute(&mut self, attribute: &'a Attribute) {
        let segments: Vec<String> = attribute.path().segments.iter().map(|segment| segment.ident.to_string()).collect();
        let name = segments.join("::");
        let at = line(attribute.pound_token.span);
        if let Some(said) = self.refusal(&name, attribute, at) {
            self.note(at, &format!("#[{name}]"), said);
        }
        visit::visit_attribute(self, attribute);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        if called.path.is_ident("cfg") && !self.asks(&called.tokens) {
            self.note(line(called.bang_token.span), "cfg!", CONDITION);
        }
        visit::visit_macro(self, called);
    }

    fn visit_expr_unsafe(&mut self, block: &'a ExprUnsafe) {
        self.refuse_unsafe(line(block.unsafe_token.span));
        visit::visit_expr_unsafe(self, block);
    }

    fn visit_signature(&mut self, signature: &'a Signature) {
        if let Safety::Unsafe(token) = &signature.safety {
            self.refuse_unsafe(line(token.span));
        }
        visit::visit_signature(self, signature);
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        if let Some(token) = &item.unsafety {
            self.refuse_unsafe(line(token.span));
        }
        visit::visit_item_impl(self, item);
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        if let Some(token) = &item.unsafety {
            self.refuse_unsafe(line(token.span));
        }
        visit::visit_item_trait(self, item);
    }

    fn visit_item_foreign_mod(&mut self, item: &'a ItemForeignMod) {
        self.refuse_unsafe(line(item.abi.extern_token.span));
        visit::visit_item_foreign_mod(self, item);
    }
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for tree in parsed {
        let mut hatches = Hatches { source: tree.source, found: Vec::new() };
        hatches.visit_file(&tree.file);
        found.append(&mut hatches.found);
        for function in functions(tree) {
            if function.attributes.iter().filter(|attribute| attribute.path().is_ident("cfg")).count() > 1 {
                found.push(format!("{}:{}: {}: {STACKED}", tree.source.path, function.line(), function.titled()));
            }
        }
    }
    found
}
