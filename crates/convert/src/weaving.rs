use std::collections::{BTreeMap, VecDeque};

use sift_core::looping::unlooped;
use sift_core::markup::markdown;
use sift_core::page::{PageEnd, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::layout::pieces;
use crate::outline::{key, plain};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRead {
    pub cause: ReadingCause,
    pub end: PageEnd,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FigureRead {
    pub above: u32,
    pub end: PageEnd,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileRead {
    pub pages: BTreeMap<u32, PageRead>,
    pub figures: BTreeMap<u32, Vec<FigureRead>>,
}

#[must_use]
pub fn woven(file: Vec<Piece>, read: &FileRead) -> Vec<Piece> {
    let named = read.pages.keys().chain(read.figures.keys());
    let mut pages: BTreeMap<u32, Vec<Piece>> = named.map(|number| (*number, Vec::new())).collect();
    let mut at = 0;
    for piece in file {
        if let Some(Place::Page(number)) = piece.place {
            at = at.max(number);
        }
        pages.entry(at).or_default().push(piece);
    }
    let page = |(number, held)| match (read.pages.get(&number), read.figures.get(&number)) {
        (Some(read), _) => together(held, read, number),
        (None, Some(figures)) => beside(held, figures, number),
        (None, None) => held,
    };
    pages.into_iter().flat_map(page).collect()
}

fn beside(held: Vec<Piece>, figures: &[FigureRead], number: u32) -> Vec<Piece> {
    let mut figures: Vec<&FigureRead> = figures.iter().collect();
    figures.sort_by_key(|figure| figure.above);
    let mut figures = figures.into_iter().peekable();
    let mut page = Vec::new();
    for (above, piece) in (0..).zip(held.into_iter().filter(|piece| !piece.marked)) {
        while let Some(figure) = figures.next_if(|figure| figure.above <= above) {
            page.extend(described(figure, number));
        }
        page.push(piece);
    }
    page.extend(figures.flat_map(|figure| described(figure, number)));
    page
}

fn described(figure: &FigureRead, number: u32) -> Vec<Piece> {
    let plain = |piece: Piece| match piece.kind {
        Kind::Heading(_) => Piece { kind: Kind::Paragraph, ..piece },
        Kind::Paragraph | Kind::Code | Kind::Item | Kind::Table => piece,
    };
    seen(&figure.text, figure.end, number).into_iter().map(plain).collect()
}

fn together(held: Vec<Piece>, read: &PageRead, number: u32) -> Vec<Piece> {
    let mut seen = seen(&read.text, read.end, number);
    let replaced = matches!(read.cause, ReadingCause::Unseen | ReadingCause::Garbled)
        && read.end == PageEnd::Whole
        && !seen.is_empty();
    let stays = |piece: &Piece| !piece.marked && (!replaced || matches!(piece.kind, Kind::Heading(_)));
    let mut page = Vec::new();
    for piece in held.into_iter().filter(stays) {
        let said = if matches!(piece.kind, Kind::Heading(_)) { key } else { plain };
        let wanted = said(&piece.text);
        let same = seen.iter().position(|block| !wanted.is_empty() && said(&block.text) == wanted);
        if let Some(same) = same {
            page.extend(seen.drain(..=same).take(same));
        }
        page.push(piece);
    }
    page.extend(seen);
    page
}

fn seen(text: &str, end: PageEnd, number: u32) -> VecDeque<Piece> {
    let once = if end == PageEnd::InLoop { unlooped(text) } else { None };
    let blocks = pieces(&markdown(once.unwrap_or(text)));
    let placed = |piece| Piece { place: Some(Place::Page(number)), marked: true, ..piece };
    blocks.into_iter().map(placed).collect()
}
