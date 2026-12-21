use std::ops::Range;

use sift_core::num::{at, far};
use sift_core::wire::{Damaged, Reader, Writer};

pub(crate) const TERMS_BLOCK: u64 = 4 << 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Term {
    pub text: String,
    pub held: u32,
    pub heads: Range<u64>,
    pub hits: Range<u64>,
}

pub(crate) struct BlockHead {
    pub(crate) first: Box<str>,
    pub(crate) start: u64,
    pub(crate) heads: u64,
    pub(crate) hits: u64,
}

pub(crate) struct HeadRef {
    pub(crate) first: Range<u32>,
    pub(crate) start: u64,
    pub(crate) heads: u64,
    pub(crate) hits: u64,
}

pub(crate) fn first_text<'a>(bytes: &'a [u8], head: &HeadRef) -> Result<&'a str, Damaged> {
    let slice = bytes.get(at(head.first.start)..at(head.first.end)).ok_or(Damaged)?;
    std::str::from_utf8(slice).map_err(|_refused| Damaged)
}

pub(crate) fn enter(block: &mut Writer, before: &str, term: &Term) {
    let shared = before.bytes().zip(term.text.bytes()).take_while(|(one, other)| one == other).count();
    let shared = (0..=shared).rev().find(|place| term.text.is_char_boundary(*place)).unwrap_or(0);
    block.number(u64::try_from(shared).unwrap_or(0));
    block.text(term.text.get(shared..).unwrap_or_default());
    block.number(u64::from(term.held));
    block.number(term.heads.end.saturating_sub(term.heads.start));
    block.number(term.hits.end.saturating_sub(term.hits.start));
}

pub(crate) fn write_head(heads: &mut Writer, head: &BlockHead) {
    heads.text(&head.first);
    for number in [head.start, head.heads, head.hits] {
        heads.number(number);
    }
}

pub(crate) fn heads(bytes: &[u8], length: u64) -> Result<Vec<HeadRef>, Damaged> {
    let mut reader = Reader::new(bytes);
    let mut heads: Vec<HeadRef> = Vec::new();
    while !reader.is_empty() {
        let first = reader.text()?;
        let after = bytes.len().saturating_sub(reader.rest().len());
        let range = Range { start: u32::try_from(after.saturating_sub(first.len()))?, end: u32::try_from(after)? };
        let head = HeadRef { first: range, start: reader.number()?, heads: reader.number()?, hits: reader.number()? };
        let ordered = match heads.last() {
            None => true,
            Some(before) => {
                let earlier = first_text(bytes, before)?;
                earlier < first && before.start < head.start
            }
        };
        let misplaced = heads.is_empty() && head.start != 0;
        if !ordered || misplaced || head.start >= length {
            return Err(Damaged);
        }
        heads.push(head);
    }
    Ok(heads)
}

pub(crate) fn walk(bytes: &[u8], head: &BlockHead, visit: &mut dyn FnMut(&Term) -> bool) -> Result<(), Damaged> {
    let mut reader = Reader::new(bytes);
    let mut term = Term { heads: head.heads..head.heads, hits: head.hits..head.hits, ..Term::default() };
    let mut first = true;
    while !reader.is_empty() {
        let shared = far(reader.number()?);
        let rest = reader.text()?;
        let risen = term.text.as_bytes().get(shared..).is_some_and(|before| first || rest.as_bytes() > before);
        if !risen || !term.text.is_char_boundary(shared) {
            return Err(Damaged);
        }
        term.text.truncate(shared);
        term.text.push_str(rest);
        term.held = reader.small()?;
        term.heads = term.heads.end..term.heads.end.checked_add(reader.number()?).ok_or(Damaged)?;
        term.hits = term.hits.end..term.hits.end.checked_add(reader.number()?).ok_or(Damaged)?;
        if first && *term.text != *head.first {
            return Err(Damaged);
        }
        first = false;
        if !visit(&term) {
            return Ok(());
        }
    }
    Ok(())
}
