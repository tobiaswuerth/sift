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

#[must_use]
pub fn woven(file: Vec<Piece>, read: &BTreeMap<u32, PageRead>) -> Vec<Piece> {
    let mut pages: BTreeMap<u32, Vec<Piece>> = read.keys().map(|number| (*number, Vec::new())).collect();
    let mut at = 0;
    for piece in file {
        if let Some(Place::Page(number)) = piece.place {
            at = at.max(number);
        }
        pages.entry(at).or_default().push(piece);
    }
    let page = |(number, held)| match read.get(&number) {
        Some(read) => together(held, read, number),
        None => held,
    };
    pages.into_iter().flat_map(page).collect()
}

fn together(held: Vec<Piece>, read: &PageRead, number: u32) -> Vec<Piece> {
    let mut seen = seen(read, number);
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

fn seen(read: &PageRead, number: u32) -> VecDeque<Piece> {
    let once = if read.end == PageEnd::InLoop { unlooped(&read.text) } else { None };
    let blocks = pieces(&markdown(once.unwrap_or(&read.text)));
    let placed = |piece| Piece { place: Some(Place::Page(number)), marked: true, ..piece };
    blocks.into_iter().map(placed).collect()
}
