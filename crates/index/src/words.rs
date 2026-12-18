use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::lex::RANGE;
use crate::terms::{BlockHead, Term, heads, walked};

pub struct RangeHead {
    pub range: u32,
    pub most: u8,
    hits: Range<usize>,
}

pub struct List {
    pub held: u32,
    pub heads: Vec<RangeHead>,
    hits: Vec<u8>,
}

impl List {
    pub fn hits(&self, head: &RangeHead) -> impl Iterator<Item = (u8, u8)> + '_ {
        let bytes = self.hits.get(head.hits.clone()).unwrap_or_default();
        bytes.as_chunks::<2>().0.iter().map(|&[offset, impact]| (offset, impact))
    }

    pub fn rows(&self) -> impl Iterator<Item = u32> + '_ {
        self.pairs().map(|(row, _)| row)
    }

    pub fn pairs(&self) -> impl Iterator<Item = (u32, u8)> + '_ {
        self.heads.iter().flat_map(move |head| {
            let start = head.range.saturating_mul(RANGE);
            self.hits(head).map(move |(offset, impact)| (start + u32::from(offset), impact))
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
        let blocks = blocks.map_err(|_| container.damaged())?;
        Ok(Self { container, blocks })
    }

    pub fn held(&self, io: Io<'_>, term: &str) -> Result<u32, Failure> {
        Ok(self.found(io, term)?.map_or(0, |term| term.held))
    }

    pub fn list(&self, io: Io<'_>, term: &str) -> Result<Option<List>, Failure> {
        match self.found(io, term)? {
            Some(term) => self.listed(io, &term).map(Some),
            None => Ok(None),
        }
    }

    pub fn listed(&self, io: Io<'_>, term: &Term) -> Result<List, Failure> {
        let heads = self.container.read(io, "heads", term.heads.clone())?;
        let hits = self.container.read(io, "hits", term.hits.clone())?;
        decoded(&heads, hits, term.held).map_err(|_| self.container.damaged())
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
        for number in middle.saturating_sub(1)..(middle + 2).min(self.blocks.len()) {
            terms.extend(self.block(io, number)?);
        }
        let place = terms.partition_point(|term| term.text.as_str() < word);
        let around = place.saturating_sub(reach)..(place + reach).min(terms.len());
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
        let end = self.blocks.get(number + 1).map_or_else(|| self.container.length("terms"), |next| next.start);
        let bytes = self.container.read(io, "terms", block.start..end)?;
        walked(&bytes, block, visit).map_err(|_| self.container.damaged())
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
            self.next += 1;
        }
        Ok(self.queue.front())
    }

    pub fn take(&mut self, text: &str) -> Option<Term> {
        self.queue.pop_front_if(|term| term.text == text)
    }
}

fn decoded(heads: &[u8], hits: Vec<u8>, held: u32) -> Result<List, Damaged> {
    let mut reader = Reader::new(heads);
    let mut list = List { held, heads: Vec::new(), hits };
    let (mut range, mut start) = (0_u32, 0_usize);
    while !reader.is_empty() {
        let step = reader.small()?;
        if step == 0 && !list.heads.is_empty() {
            return Err(Damaged);
        }
        range = range.checked_add(step).ok_or(Damaged)?;
        let end = start + 2 * (usize::from(reader.byte()?) + 1);
        list.heads.push(RangeHead { range, most: reader.byte()?, hits: start..end });
        start = end;
    }
    let whole = start == list.hits.len() && wide(start / 2) == u64::from(held);
    if whole { Ok(list) } else { Err(Damaged) }
}
