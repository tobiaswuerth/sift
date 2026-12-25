use std::collections::{BTreeMap, HashSet, VecDeque};

use sift_core::looping::unlooped;
use sift_core::markup::markdown;
use sift_core::page::{PageEnd, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::layout::pieces;
use crate::outline::{key, plain};
use crate::page_parts::PageParts;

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
        (Some(page), _) => {
            let before = number.checked_sub(1).and_then(|before| read.pages.get(&before));
            together(held, page, before, number)
        }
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
    let PageParts { header, body, footer } = parts(&figure.text, figure.end);
    let read: Vec<Piece> = [header, body, footer].iter().flat_map(|part| blocks(part, number)).map(unheaded).collect();
    if read.iter().any(lettered) { read } else { Vec::new() }
}

fn unheaded(piece: Piece) -> Piece {
    match piece.kind {
        Kind::Heading(_) => Piece { kind: Kind::Paragraph, ..piece },
        Kind::Paragraph | Kind::Code | Kind::Item | Kind::Table => piece,
    }
}

#[derive(PartialEq, Eq)]
enum BlockStanding {
    Body,
    Running,
    Repeated,
}

struct SeenBlock {
    piece: Piece,
    standing: BlockStanding,
}

fn together(held: Vec<Piece>, read: &PageRead, before: Option<&PageRead>, number: u32) -> Vec<Piece> {
    let earlier = before.map_or_else(PageParts::default, |before| parts(&before.text, before.end));
    let mut seen = seen(&parts(&read.text, read.end), &earlier, number);
    let replaced = matches!(read.cause, ReadingCause::Unseen | ReadingCause::Garbled)
        && read.end == PageEnd::Whole
        && !seen.is_empty();
    let stays = |piece: &Piece| !piece.marked && (!replaced || matches!(piece.kind, Kind::Heading(_)));
    let mut page = Vec::new();
    for piece in held.into_iter().filter(stays) {
        if let Some(same) = same(&seen, &piece) {
            page.extend(seen.drain(..=same).take(same).filter_map(fresh));
        }
        page.push(piece);
    }
    page.extend(seen.into_iter().filter_map(fresh));
    page
}

fn lettered(piece: &Piece) -> bool {
    piece.text.contains(char::is_alphanumeric)
}

fn fresh(block: SeenBlock) -> Option<Piece> {
    (block.standing != BlockStanding::Repeated).then_some(block.piece)
}

fn same(seen: &VecDeque<SeenBlock>, piece: &Piece) -> Option<usize> {
    let headed = matches!(piece.kind, Kind::Heading(_));
    let said = if headed { key } else { plain };
    let wanted = said(&piece.text);
    let alike = |block: &SeenBlock| !headed || block.standing == BlockStanding::Body;
    seen.iter().position(|block| !wanted.is_empty() && alike(block) && said(&block.piece.text) == wanted)
}

fn seen(page: &PageParts, before: &PageParts, number: u32) -> VecDeque<SeenBlock> {
    let body = blocks(&page.body, number).into_iter().map(|piece| SeenBlock { piece, standing: BlockStanding::Body });
    let header = running(&page.header, &before.header, number);
    let seen: VecDeque<SeenBlock> =
        header.into_iter().chain(body).chain(running(&page.footer, &before.footer, number)).collect();
    if seen.iter().any(|block| lettered(&block.piece)) { seen } else { VecDeque::new() }
}

fn running(part: &str, before: &str, number: u32) -> Vec<SeenBlock> {
    let told: HashSet<String> = blocks(before, number).iter().map(|piece| plain(&piece.text)).collect();
    let block = |piece: Piece| {
        let standing =
            if told.contains(&plain(&piece.text)) { BlockStanding::Repeated } else { BlockStanding::Running };
        SeenBlock { piece: unheaded(piece), standing }
    };
    blocks(part, number).into_iter().map(block).collect()
}

fn parts(text: &str, end: PageEnd) -> PageParts {
    let once = if end == PageEnd::InLoop { unlooped(text) } else { None };
    PageParts::of(once.unwrap_or(text))
}

fn blocks(part: &str, number: u32) -> Vec<Piece> {
    let placed = |piece| Piece { place: Some(Place::Page(number)), marked: true, ..piece };
    pieces(&markdown(part)).into_iter().map(placed).collect()
}
