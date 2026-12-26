use proc_macro2::{TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Expr, Token};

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
