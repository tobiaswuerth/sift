use std::collections::BTreeSet;

use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Field, ImplItemConst, Item, ItemConst, ItemEnum, ItemStatic, ItemStruct, ItemTrait, ItemType, ItemUnion, Visibility,
};

use crate::blanks::packed;
use crate::sources::Source;
use crate::syntax::{Function, Parsed, functions, last_line, line, owner_of};

const JOINT: char = '.';
const PATH: char = ':';
const BETWEEN: char = ',';
const UNTAKEN: &[&str] = &["_", "."];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    File,
    Function,
    Constant,
    Shape,
    Methods,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Visible {
    Module,
    Crate,
    Everywhere,
}

pub struct Member {
    pub name: String,
    pub forms: Vec<String>,
    pub visible: Visible,
}

pub struct Piece<'a> {
    pub source: &'a Source,
    pub place: String,
    pub name: String,
    pub form: Form,
    pub text: String,
    pub members: Vec<Member>,
    pub words: BTreeSet<&'a str>,
    pub touched: BTreeSet<String>,
}

impl Piece<'_> {
    #[must_use]
    pub fn product(&self) -> bool {
        self.source.path.starts_with("crates/") && !self.source.test() && !self.source.support()
    }
}

fn joined(before: &str, name: &str) -> String {
    format!("{before}{JOINT}{name}")
}

fn built(owner: &str) -> String {
    format!("{owner}()")
}

fn grouped(tree: Option<&TokenTree>, kind: Delimiter) -> Option<&Group> {
    match tree {
        Some(TokenTree::Group(group)) if group.delimiter() == kind => Some(group),
        _ => None,
    }
}

fn marked(tree: Option<&TokenTree>, sign: char) -> bool {
    matches!(tree, Some(TokenTree::Punct(mark)) if mark.as_char() == sign)
}

fn builds(trees: &[TokenTree], at: usize) -> bool {
    let before = |back: usize| at.checked_sub(back).and_then(|at| trees.get(at));
    let after = trees.get(at.saturating_add(1));
    if let Some(group) = grouped(after, Delimiter::Parenthesis) {
        return group.stream().into_iter().any(|held| !UNTAKEN.contains(&held.to_string().as_str()));
    }
    let alone = |tree: Option<&TokenTree>| tree.is_none() || marked(tree, BETWEEN);
    (marked(before(1), PATH) && marked(before(2), PATH)) || (alone(before(1)) && alone(after))
}

fn gather(stream: TokenStream, touched: &mut BTreeSet<String>) {
    let trees: Vec<TokenTree> = stream.into_iter().collect();
    let before = |at: usize, back: usize| at.checked_sub(back).and_then(|at| trees.get(at));
    for (at, tree) in trees.iter().enumerate() {
        let member = marked(before(at, 1), JOINT) && !marked(before(at, 2), JOINT);
        let called = grouped(trees.get(at.saturating_add(1)), Delimiter::Parenthesis).is_some();
        if member && !called {
            touched.extend(tree.to_string().split(JOINT).map(|number| joined("", number)));
        }
        if let (Some(TokenTree::Ident(shape)), Some(group)) = (before(at, 1), grouped(Some(tree), Delimiter::Brace)) {
            let inside = group.stream().into_iter().filter(|held| matches!(held, TokenTree::Ident(_)));
            touched.extend(inside.map(|held| joined(&shape.to_string(), &held.to_string())));
        }
        if let TokenTree::Ident(owner) = tree {
            touched.extend(builds(&trees, at).then(|| built(&owner.to_string())));
        }
        if let TokenTree::Group(group) = tree {
            gather(group.stream(), touched);
        }
    }
}

fn touched(function: &Function<'_>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    gather(function.signature.to_token_stream(), &mut found);
    gather(function.block.to_token_stream(), &mut found);
    found
}

fn words(lines: &[String]) -> BTreeSet<&str> {
    lines.iter().flat_map(|line| line.split(|letter: char| !(letter.is_alphanumeric() || letter == '_'))).collect()
}

const fn visible(written: &Visibility) -> Visible {
    match written {
        Visibility::Inherited => Visible::Module,
        Visibility::Restricted(_) => Visible::Crate,
        Visibility::Public(_) => Visible::Everywhere,
    }
}

fn titled(number: usize, field: &Field) -> String {
    field.ident.as_ref().map_or_else(|| number.to_string(), ToString::to_string)
}

fn made(owner: &str, field: &Field) -> String {
    field.ident.as_ref().map_or_else(|| built(owner), |name| joined(owner, &name.to_string()))
}

fn members(shape: &ItemStruct) -> Vec<Member> {
    let owner = shape.ident.to_string();
    let member = |(number, field): (usize, &Field)| {
        let name = titled(number, field);
        Member { forms: vec![joined("", &name), made(&owner, field)], visible: visible(&field.vis), name }
    };
    shape.fields.iter().enumerate().map(member).collect()
}

fn variants(shape: &ItemEnum) -> Vec<Member> {
    let mut found = Vec::new();
    for variant in &shape.variants {
        let owner = variant.ident.to_string();
        found.extend(variant.fields.iter().enumerate().map(|(number, field)| Member {
            name: joined(&owner, &titled(number, field)),
            forms: vec![made(&owner, field)],
            visible: visible(&shape.vis),
        }));
    }
    found
}

struct Title {
    name: String,
    form: Form,
}

fn piece<'a>(source: &'a Source, title: Title, lines: &'a [String]) -> Piece<'a> {
    let Title { name, form } = title;
    let place = if form == Form::File { source.path.clone() } else { format!("{} {name}", source.path) };
    let (text, words) = (packed(lines), words(lines));
    Piece { source, place, name, form, text, members: Vec::new(), words, touched: BTreeSet::new() }
}

fn cut<'a>(source: &'a Source, title: Title, node: &impl Spanned) -> Piece<'a> {
    let span = node.span();
    piece(source, title, source.lines.get(line(span).saturating_sub(1)..last_line(span)).unwrap_or_default())
}

struct Cutter<'a> {
    source: &'a Source,
    found: Vec<Piece<'a>>,
}

impl<'a> Visit<'a> for Cutter<'_> {
    fn visit_item(&mut self, item: &'a Item) {
        if let Item::Struct(ItemStruct { ident, .. })
        | Item::Enum(ItemEnum { ident, .. })
        | Item::Union(ItemUnion { ident, .. })
        | Item::Type(ItemType { ident, .. })
        | Item::Trait(ItemTrait { ident, .. }) = item
        {
            let members = if let Item::Struct(shape) = item {
                members(shape)
            } else if let Item::Enum(shape) = item {
                variants(shape)
            } else {
                Vec::new()
            };
            let title = Title { name: ident.to_string(), form: Form::Shape };
            self.found.push(Piece { members, ..cut(self.source, title, item) });
        }
        if let Item::Const(ItemConst { ident, .. }) | Item::Static(ItemStatic { ident, .. }) = item {
            self.found.push(cut(self.source, Title { name: ident.to_string(), form: Form::Constant }, item));
        }
        if let Item::Impl(methods) = item {
            self.found.push(cut(self.source, Title { name: owner_of(&methods.self_ty), form: Form::Methods }, item));
        }
        visit::visit_item(self, item);
    }

    fn visit_impl_item_const(&mut self, item: &'a ImplItemConst) {
        self.found.push(cut(self.source, Title { name: item.ident.to_string(), form: Form::Constant }, item));
        visit::visit_impl_item_const(self, item);
    }
}

fn function<'a>(source: &'a Source, function: &Function<'_>) -> Option<Piece<'a>> {
    let title = Title { name: function.titled(), form: Form::Function };
    let lines = source.lines.get(function.whole()?)?;
    Some(Piece { touched: touched(function), ..piece(source, title, lines) })
}

#[must_use]
pub fn pieces<'a>(parsed: &'a [Parsed<'a>]) -> Vec<Piece<'a>> {
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| tree.source.path.starts_with("crates/")) {
        found.push(piece(tree.source, Title { name: String::new(), form: Form::File }, &tree.source.lines));
        found.extend(functions(tree).iter().filter_map(|written| function(tree.source, written)));
        let mut cutter = Cutter { source: tree.source, found: Vec::new() };
        cutter.visit_file(&tree.file);
        found.append(&mut cutter.found);
    }
    found
}
