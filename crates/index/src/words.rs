use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::rows::RANGE;
use crate::terms::{BlockHead, Term, heads, walk};

pub struct RangeHead {
    pub range: u32,
    pub most: u8,
    pub span: Range<usize>,
}

pub struct List {
    pub held: u32,
    pub heads: Vec<RangeHead>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InRange {
    pub offset: u8,
    pub impact: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posting {
    pub row: u32,
    pub impact: u8,
}

impl List {
    pub fn hits(&self, head: &RangeHead) -> impl Iterator<Item = InRange> + '_ {
        let bytes = self.bytes.get(head.span.clone()).unwrap_or_default();
        bytes.as_chunks::<2>().0.iter().map(|&[offset, impact]| InRange { offset, impact })
    }

    pub fn rows(&self) -> impl Iterator<Item = u32> + '_ {
        self.postings().map(|posting| posting.row)
    }

    pub fn postings(&self) -> impl Iterator<Item = Posting> + '_ {
        self.heads.iter().flat_map(move |head| {
            let start = head.range.saturating_mul(RANGE);
            self.hits(head)
                .map(move |hit| Posting { row: start.saturating_add(u32::from(hit.offset)), impact: hit.impact })
        })
    }
}

pub struct Words {
    container: Arc<Container>,
    blocks: Vec<BlockHead>,
}

fn enclosing(blocks: &[BlockHead], text: &str) -> Option<usize> {
    blocks.partition_point(|block| &*block.first <= text).checked_sub(1)
}

impl Words {
    pub fn open(io: Io<'_>, container: Arc<Container>) -> Result<Self, Failure> {
        let blocks = heads(&container.whole(io, "term-heads")?, container.length("terms"));
        let blocks = blocks.map_err(|Damaged| container.damaged())?;
        if container.length("terms") > 0 && blocks.is_empty() {
            return Err(container.damaged());
        }
        Ok(Self { container, blocks })
    }

    pub fn held(&self, io: Io<'_>, term: &str) -> Result<u32, Failure> {
        Ok(self.found(io, term)?.map_or(0, |term| term.held))
    }

    pub fn list(&self, io: Io<'_>, term: &str) -> Result<Option<List>, Failure> {
        self.found(io, term)?.map(|found| self.listed(io, &found)).transpose()
    }

    pub fn listed(&self, io: Io<'_>, term: &Term) -> Result<List, Failure> {
        let heads = self.container.read(io, "heads", term.heads.clone())?;
        let hits = self.container.read(io, "hits", term.hits.clone())?;
        decoded(&heads, hits, term.held).map_err(|Damaged| self.container.damaged())
    }

    pub fn starting(&self, io: Io<'_>, prefix: &str, visit: &mut dyn FnMut(&Term) -> bool) -> Result<(), Failure> {
        let mut going = true;
        for number in enclosing(&self.blocks, prefix).unwrap_or(0)..self.blocks.len() {
            self.walk(io, number, &mut |term| {
                going = term.text.as_str() < prefix || (term.text.starts_with(prefix) && visit(term));
                going
            })?;
            if !going {
                break;
            }
        }
        Ok(())
    }

    pub fn near(&self, io: Io<'_>, word: &str, reach: usize) -> Result<Vec<Term>, Failure> {
        let middle = enclosing(&self.blocks, word).unwrap_or(0);
        let mut terms = Vec::new();
        for number in middle.saturating_sub(1)..middle.saturating_add(2).min(self.blocks.len()) {
            terms.extend(self.block(io, number)?);
        }
        let place = terms.partition_point(|term| term.text.as_str() < word);
        let around = place.saturating_sub(reach)..place.saturating_add(reach).min(terms.len());
        Ok(terms.drain(around).collect())
    }

    #[must_use]
    pub const fn terms(&self) -> Terms<'_> {
        Terms { words: self, next: 0, queue: VecDeque::new() }
    }

    fn found(&self, io: Io<'_>, text: &str) -> Result<Option<Term>, Failure> {
        let Some(number) = enclosing(&self.blocks, text) else { return Ok(None) };
        let mut found = None;
        self.walk(io, number, &mut |term| {
            found = (term.text == text).then(|| term.clone());
            term.text.as_str() < text
        })?;
        Ok(found)
    }

    fn walk(&self, io: Io<'_>, number: usize, visit: &mut dyn FnMut(&Term) -> bool) -> Result<(), Failure> {
        let Some(block) = self.blocks.get(number) else { return Ok(()) };
        let end =
            self.blocks.get(number.saturating_add(1)).map_or_else(|| self.container.length("terms"), |next| next.start);
        let bytes = self.container.read(io, "terms", block.start..end)?;
        walk(&bytes, block, visit).map_err(|Damaged| self.container.damaged())
    }

    fn block(&self, io: Io<'_>, number: usize) -> Result<VecDeque<Term>, Failure> {
        let mut terms = VecDeque::new();
        self.walk(io, number, &mut |term| {
            terms.push_back(term.clone());
            true
        })?;
        Ok(terms)
    }
}

pub struct Terms<'a> {
    words: &'a Words,
    next: usize,
    queue: VecDeque<Term>,
}

impl Terms<'_> {
    pub fn peek(&mut self, io: Io<'_>) -> Result<Option<&Term>, Failure> {
        while self.queue.is_empty() && self.next < self.words.blocks.len() {
            self.queue = self.words.block(io, self.next)?;
            self.next = self.next.saturating_add(1);
        }
        Ok(self.queue.front())
    }

    pub fn take(&mut self, text: &str) -> Option<Term> {
        self.queue.pop_front_if(|term| term.text == text)
    }
}

fn decoded(heads: &[u8], hits: Vec<u8>, held: u32) -> Result<List, Damaged> {
    let mut reader = Reader::new(heads);
    let mut list = List { held, heads: Vec::new(), bytes: hits };
    let (mut range, mut start) = (0_u32, 0_usize);
    while !reader.is_empty() {
        let step = reader.small()?;
        if step == 0 && !list.heads.is_empty() {
            return Err(Damaged);
        }
        range = range.checked_add(step).ok_or(Damaged)?;
        let length =
            usize::from(reader.byte()?).checked_add(1).and_then(|count| count.checked_mul(2)).ok_or(Damaged)?;
        let end = start.checked_add(length).ok_or(Damaged)?;
        let most = reader.byte()?;
        let pair = list.bytes.get(start..end).ok_or(Damaged)?;
        let shown = pair.as_chunks::<2>().0.iter().map(|&[_, impact]| impact).max();
        if shown != Some(most) {
            return Err(Damaged);
        }
        list.heads.push(RangeHead { range, most, span: start..end });
        start = end;
    }
    let whole = start == list.bytes.len() && wide(start / 2) == u64::from(held);
    if whole { Ok(list) } else { Err(Damaged) }
}
