use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sift_core::num::{thin, wide};
use sift_core::rows::{RowSet, occupied};
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::rows::RANGE;
use crate::terms::{BlockHead, HeadRef, Term, first_text, heads, walk as term_walk};

#[derive(Default)]
pub struct Survey {
    postings: AtomicU64,
    scored: AtomicU64,
    bytes: AtomicU64,
    ranges: AtomicU64,
    pointers: AtomicU64,
    reads: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Surveyed {
    pub postings: u64,
    pub scored: u64,
    pub bytes: u64,
    pub ranges: u64,
    pub pointers: u64,
    pub reads: u64,
}

impl Survey {
    pub fn add_postings(&self, count: u64) {
        self.postings.fetch_add(count, Ordering::SeqCst);
    }

    pub fn note_score(&self, count: u64) {
        self.scored.fetch_add(count, Ordering::SeqCst);
    }

    pub fn add_bytes(&self, count: u64) {
        self.bytes.fetch_add(count, Ordering::SeqCst);
    }

    pub fn add_ranges(&self, count: u64) {
        self.ranges.fetch_add(count, Ordering::SeqCst);
    }

    pub fn note_pointer(&self) {
        self.pointers.fetch_add(1, Ordering::SeqCst);
    }

    #[must_use]
    pub fn surveyed(&self) -> Surveyed {
        Surveyed {
            postings: self.postings.load(Ordering::SeqCst),
            scored: self.scored.load(Ordering::SeqCst),
            bytes: self.bytes.load(Ordering::SeqCst),
            ranges: self.ranges.load(Ordering::SeqCst),
            pointers: self.pointers.load(Ordering::SeqCst),
            reads: self.reads.load(Ordering::SeqCst),
        }
    }
}

pub struct RangeHead {
    pub range: u32,
    pub most: u8,
    pub span: Range<usize>,
}

pub struct HitsAt {
    container: Arc<Container>,
    hits: Range<u64>,
}

impl HitsAt {
    fn stretch(&self, io: Io<'_>, span: &Range<usize>, survey: &Survey) -> Result<Vec<u8>, Failure> {
        let base = self.hits.start;
        let start = base.saturating_add(wide(span.start));
        let end = base.saturating_add(wide(span.end));
        let bytes = self.container.read(io, "hits", start..end)?;
        survey.add_bytes(wide(bytes.len()));
        survey.add_postings(wide(bytes.len() / 2));
        survey.reads.fetch_add(1, Ordering::SeqCst);
        Ok(bytes)
    }

    fn sound(&self, head: &RangeHead, shown: Option<u8>) -> Result<(), Failure> {
        if shown == Some(head.most) { Ok(()) } else { Err(self.container.damaged()) }
    }

    fn range(&self, io: Io<'_>, head: &RangeHead, survey: &Survey) -> Result<Vec<InRange>, Failure> {
        let bytes = self.stretch(io, &head.span, survey)?;
        let pairs = bytes.as_chunks::<2>().0;
        self.sound(head, pairs.iter().map(|&[_, impact]| impact).max())?;
        Ok(pairs.iter().map(|&[offset, impact]| InRange { offset, impact }).collect())
    }
}

pub struct List {
    pub held: u32,
    pub heads: Vec<RangeHead>,
    pub bytes: Vec<u8>,
    pub origin: Option<HitsAt>,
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

    pub fn range(&self, io: Io<'_>, head: &RangeHead, survey: &Survey) -> Result<Vec<InRange>, Failure> {
        self.origin.as_ref().map_or_else(|| Ok(self.hits(head).collect()), |origin| origin.range(io, head, survey))
    }

    pub(crate) fn stretch(&self, io: Io<'_>, span: &Range<usize>, survey: &Survey) -> Result<Option<Vec<u8>>, Failure> {
        self.origin.as_ref().map(|origin| origin.stretch(io, span, survey)).transpose()
    }

    pub(crate) fn sound(&self, head: &RangeHead, shown: Option<u8>) -> Result<(), Failure> {
        self.origin.as_ref().map_or(Ok(()), |origin| origin.sound(head, shown))
    }

    pub fn live(&self, io: Io<'_>, dead: &RowSet, survey: &Survey) -> Result<u32, Failure> {
        let mut gone = 0_u32;
        for head in &self.heads {
            let start = head.range.saturating_mul(RANGE);
            if !occupied(dead, start..start.saturating_add(RANGE)) {
                continue;
            }
            let died = |hit: &InRange| dead.contains(start.saturating_add(u32::from(hit.offset)));
            let hits = self.range(io, head, survey)?;
            gone = gone.saturating_add(thin(hits.iter().filter(|hit| died(hit)).count()));
        }
        Ok(self.held.saturating_sub(gone))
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
    head_bytes: Box<[u8]>,
    blocks: Vec<HeadRef>,
}

fn enclosing(words: &Words, text: &str) -> Result<Option<usize>, Failure> {
    let (mut low, mut high) = (0_usize, words.blocks.len());
    while low < high {
        let middle = low.saturating_add(high.saturating_sub(low) / 2);
        let Some(block) = words.blocks.get(middle) else { break };
        let first = first_text(&words.head_bytes, block).map_err(|_refused| words.container.damaged())?;
        if first <= text {
            low = middle.saturating_add(1);
        } else {
            high = middle;
        }
    }
    Ok(low.checked_sub(1))
}

impl Words {
    pub fn open(io: Io<'_>, container: Arc<Container>) -> Result<Self, Failure> {
        let head_bytes = container.whole(io, "term-heads")?;
        let blocks = heads(&head_bytes, container.length("terms"));
        let blocks = blocks.map_err(|Damaged| container.damaged())?;
        if container.length("terms") > 0 && blocks.is_empty() {
            return Err(container.damaged());
        }
        Ok(Self { container, head_bytes: head_bytes.into_boxed_slice(), blocks })
    }

    pub fn held(&self, io: Io<'_>, term: &str) -> Result<u32, Failure> {
        Ok(found(self, io, term)?.map_or(0, |term| term.held))
    }

    pub fn list(&self, io: Io<'_>, term: &str) -> Result<Option<List>, Failure> {
        found(self, io, term)?.map(|found| read_list(self, io, &found, None)).transpose()
    }

    pub fn list_counted(&self, io: Io<'_>, term: &str, survey: &Survey) -> Result<Option<List>, Failure> {
        found(self, io, term)?.map(|found| read_list(self, io, &found, Some(survey))).transpose()
    }

    pub fn listed(&self, io: Io<'_>, term: &Term) -> Result<List, Failure> {
        read_list(self, io, term, None)
    }

    pub fn bounds(&self, io: Io<'_>, term: &str, survey: &Survey) -> Result<Option<List>, Failure> {
        let Some(found) = found(self, io, term)? else { return Ok(None) };
        let heads = self.container.read(io, "heads", found.heads.clone())?;
        survey.add_bytes(wide(heads.len()));
        let list = bounded(&heads, &found, Arc::clone(&self.container)).map_err(|Damaged| self.container.damaged())?;
        Ok(Some(list))
    }

    pub fn starting(&self, io: Io<'_>, prefix: &str, visit: &mut dyn FnMut(&Term) -> bool) -> Result<(), Failure> {
        let mut going = true;
        for number in enclosing(self, prefix)?.unwrap_or(0)..self.blocks.len() {
            walk(self, io, number, &mut |term| {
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
        let middle = enclosing(self, word)?.unwrap_or(0);
        let mut terms = Vec::new();
        for number in middle.saturating_sub(1)..middle.saturating_add(2).min(self.blocks.len()) {
            terms.extend(block(self, io, number)?);
        }
        let place = terms.partition_point(|term| term.text.as_str() < word);
        let around = place.saturating_sub(reach)..place.saturating_add(reach).min(terms.len());
        Ok(terms.drain(around).collect())
    }

    #[must_use]
    pub const fn terms(&self) -> Terms<'_> {
        Terms { words: self, blocks: 0..self.blocks.len(), queue: VecDeque::new() }
    }
}

fn found(words: &Words, io: Io<'_>, text: &str) -> Result<Option<Term>, Failure> {
    let Some(number) = enclosing(words, text)? else { return Ok(None) };
    let mut found = None;
    walk(words, io, number, &mut |term| {
        found = (term.text == text).then(|| term.clone());
        term.text.as_str() < text
    })?;
    Ok(found)
}

fn walk(words: &Words, io: Io<'_>, number: usize, visit: &mut dyn FnMut(&Term) -> bool) -> Result<(), Failure> {
    let Some(block) = words.blocks.get(number) else { return Ok(()) };
    let end =
        words.blocks.get(number.saturating_add(1)).map_or_else(|| words.container.length("terms"), |next| next.start);
    let bytes = words.container.read(io, "terms", block.start..end)?;
    let head = BlockHead {
        first: first_text(&words.head_bytes, block).map_err(|_refused| words.container.damaged())?.into(),
        start: block.start,
        heads: block.heads,
        hits: block.hits,
    };
    term_walk(&bytes, &head, visit).map_err(|Damaged| words.container.damaged())
}

fn block(words: &Words, io: Io<'_>, number: usize) -> Result<VecDeque<Term>, Failure> {
    let mut terms = VecDeque::new();
    walk(words, io, number, &mut |term| {
        terms.push_back(term.clone());
        true
    })?;
    Ok(terms)
}

pub struct Terms<'a> {
    words: &'a Words,
    blocks: Range<usize>,
    queue: VecDeque<Term>,
}

impl Terms<'_> {
    pub fn peek(&mut self, io: Io<'_>) -> Result<Option<&Term>, Failure> {
        while self.queue.is_empty() {
            let Some(number) = self.blocks.clone().next() else { break };
            self.queue = block(self.words, io, number)?;
            self.blocks.next();
        }
        Ok(self.queue.front())
    }

    pub fn take(&mut self, text: &str) -> Option<Term> {
        self.queue.pop_front_if(|term| term.text == text)
    }
}

fn read_list(words: &Words, io: Io<'_>, term: &Term, survey: Option<&Survey>) -> Result<List, Failure> {
    let heads = words.container.read(io, "heads", term.heads.clone())?;
    let hits = words.container.read(io, "hits", term.hits.clone())?;
    if let Some(survey) = survey {
        survey.add_bytes(wide(heads.len().saturating_add(hits.len())));
        survey.add_postings(wide(hits.len() / 2));
    }
    decoded(&heads, hits, term.held).map_err(|Damaged| words.container.damaged())
}

fn bounded(heads: &[u8], term: &Term, container: Arc<Container>) -> Result<List, Damaged> {
    let ParsedHeads { heads: range_heads, length: total } = decoded_heads(heads)?;
    let length = wide(total);
    let held = wide(total / 2);
    let whole = length == term.hits.end.saturating_sub(term.hits.start) && held == u64::from(term.held);
    if !whole {
        return Err(Damaged);
    }
    let origin = HitsAt { container, hits: term.hits.clone() };
    Ok(List { held: term.held, heads: range_heads, bytes: Vec::new(), origin: Some(origin) })
}

fn decoded(heads: &[u8], hits: Vec<u8>, held: u32) -> Result<List, Damaged> {
    let ParsedHeads { heads: range_heads, length: total } = decoded_heads(heads)?;
    let whole = total == hits.len() && wide(total / 2) == u64::from(held);
    if !whole {
        return Err(Damaged);
    }
    let sound = range_heads.iter().all(|head| {
        let shown =
            hits.get(head.span.clone()).unwrap_or_default().as_chunks::<2>().0.iter().map(|&[_, impact]| impact).max();
        shown == Some(head.most)
    });
    if !sound {
        return Err(Damaged);
    }
    Ok(List { held, heads: range_heads, bytes: hits, origin: None })
}

struct ParsedHeads {
    heads: Vec<RangeHead>,
    length: usize,
}

const MOST_RANGE: u32 = u32::MAX / RANGE;

fn decoded_heads(heads: &[u8]) -> Result<ParsedHeads, Damaged> {
    let mut reader = Reader::new(heads);
    let mut found: Vec<RangeHead> = Vec::new();
    let (mut range, mut start) = (0_u32, 0_usize);
    while !reader.is_empty() {
        let step = reader.small()?;
        if step == 0 && !found.is_empty() {
            return Err(Damaged);
        }
        range = range.checked_add(step).ok_or(Damaged)?;
        if range > MOST_RANGE {
            return Err(Damaged);
        }
        let length =
            usize::from(reader.byte()?).checked_add(1).and_then(|count| count.checked_mul(2)).ok_or(Damaged)?;
        let end = start.checked_add(length).ok_or(Damaged)?;
        let most = reader.byte()?;
        found.push(RangeHead { range, most, span: start..end });
        start = end;
    }
    Ok(ParsedHeads { heads: found, length: start })
}
