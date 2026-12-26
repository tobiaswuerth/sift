use proc_macro2::{Group, TokenStream, TokenTree};
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::token::{Brace, Bracket, Colon, Comma, FatArrow, If, Semi};
use syn::visit::Visit;
use syn::{Attribute, Expr, Lit, Macro, Meta, Pat, Path, Token};

use crate::syntax::line;

const MATCHING: &[&str] = &["matches", "assert_matches", "debug_assert_matches"];
const DOCUMENT: &str = "json";
const NAMING_KEYS: &[&str] = &[
    "default",
    "deserialize_with",
    "serialize_with",
    "with",
    "skip_serializing_if",
    "try_from",
    "from",
    "into",
    "remote",
];

pub struct Nested {
    pub name: String,
    pub line: usize,
}

#[derive(Default)]
pub struct Inside {
    pub expressions: Vec<Expr>,
    pub patterns: Vec<Pat>,
}

fn part(input: ParseStream<'_>, mut each: impl FnMut(ParseStream<'_>) -> syn::Result<()>) -> syn::Result<()> {
    while !input.is_empty() {
        each(input)?;
        if !input.is_empty() {
            input.parse::<Comma>()?;
        }
    }
    Ok(())
}

fn listed(input: ParseStream<'_>) -> syn::Result<Inside> {
    let mut inside = Inside::default();
    part(input, |piece| {
        inside.expressions.push(piece.parse()?);
        let paired = piece.parse::<Option<FatArrow>>()?.is_some() || piece.parse::<Option<Semi>>()?.is_some();
        if paired {
            inside.expressions.push(piece.parse()?);
        }
        Ok(())
    })?;
    Ok(inside)
}

fn matching(input: ParseStream<'_>) -> syn::Result<Inside> {
    let value = input.parse()?;
    input.parse::<Comma>()?;
    let pattern = Pat::parse_multi_with_leading_vert(input)?;
    let mut expressions = vec![value];
    if input.parse::<Option<If>>()?.is_some() {
        expressions.push(input.parse()?);
    }
    if input.parse::<Option<Comma>>()?.is_some() {
        expressions.extend(listed(input)?.expressions);
    }
    Ok(Inside { expressions, patterns: vec![pattern] })
}

fn within(input: ParseStream<'_>, each: impl FnMut(ParseStream<'_>) -> syn::Result<()>) -> syn::Result<()> {
    let group: Group = input.parse()?;
    (|held: ParseStream<'_>| part(held, each)).parse2(group.stream())
}

fn document(input: ParseStream<'_>, into: &mut Vec<Expr>) -> syn::Result<()> {
    if input.peek(Brace) {
        let field = |field: ParseStream<'_>| {
            into.push(field.parse()?);
            field.parse::<Colon>()?;
            document(field, into)
        };
        return within(input, field);
    }
    if input.peek(Bracket) {
        return within(input, |item| document(item, into));
    }
    into.push(input.parse()?);
    Ok(())
}

fn written(input: ParseStream<'_>) -> syn::Result<Inside> {
    let mut inside = Inside::default();
    document(input, &mut inside.expressions)?;
    Ok(inside)
}

#[must_use]
pub fn inside(called: &Macro) -> Option<Inside> {
    let name = called.path.segments.last().map_or_else(String::new, |last| last.ident.to_string());
    let tokens = called.tokens.clone();
    if tokens.clone().into_iter().all(|token| matches!(token, TokenTree::Punct(_))) {
        return Some(Inside::default());
    }
    let read = if MATCHING.contains(&name.as_str()) {
        matching.parse2(tokens)
    } else if name == DOCUMENT {
        written.parse2(tokens)
    } else {
        listed.parse2(tokens)
    };
    read.ok()
}

impl Inside {
    pub fn visit(&self, visitor: &mut impl for<'a> Visit<'a>) {
        for expression in &self.expressions {
            visitor.visit_expr(expression);
        }
        for pattern in &self.patterns {
            visitor.visit_pat(pattern);
        }
    }
}

pub fn walk(visitor: &mut impl for<'a> Visit<'a>, called: &Macro) {
    if let Some(inside) = inside(called) {
        inside.visit(visitor);
    }
}

fn parts(path: &Path) -> Vec<String> {
    path.segments.iter().map(|segment| segment.ident.to_string()).collect()
}

fn named_by(meta: &Meta) -> Option<Vec<String>> {
    let Meta::NameValue(pair) = meta else { return None };
    if let Expr::Path(named) = &pair.value {
        return Some(parts(&named.path));
    }
    let Expr::Lit(held) = &pair.value else { return None };
    let Lit::Str(text) = &held.lit else { return None };
    let keyed = NAMING_KEYS.iter().any(|key| pair.path.is_ident(key));
    text.parse::<Path>().ok().filter(|_| keyed).map(|path| parts(&path))
}

#[must_use]
pub fn attributed(attribute: &Attribute) -> Vec<Vec<String>> {
    let held = attribute.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated);
    held.map_or_default(|held| held.iter().filter_map(named_by).collect())
}

#[must_use]
pub fn seen<Seer: Default>(look: impl FnOnce(&mut Seer)) -> Seer {
    let mut seer = Seer::default();
    look(&mut seer);
    seer
}

#[must_use]
pub fn nested(tokens: TokenStream) -> Vec<Nested> {
    let (mut found, mut named, mut called) = (Vec::new(), None, None);
    every(tokens, &mut |token| {
        if let (TokenTree::Group(_), Some(name)) = (token, called.take()) {
            found.push(name);
        }
        let marks = matches!(token, TokenTree::Punct(mark) if mark.as_char() == '!');
        called = named.take().filter(|_| marks);
        if let TokenTree::Ident(name) = token {
            named = Some(Nested { name: name.to_string(), line: line(name.span()) });
        }
    });
    found
}

pub fn every(tokens: TokenStream, each: &mut dyn FnMut(&TokenTree)) {
    for token in tokens {
        each(&token);
        if let TokenTree::Group(group) = token {
            every(group.stream(), each);
        }
    }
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
