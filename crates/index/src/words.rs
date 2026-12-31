use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use sift_core::num::{at, thin, wide};
use sift_core::rows::{RowSet, occupied};
use sift_core::wire::{Damaged, Reader};
use sift_store::container::{Container, Loan};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::packed_places::{POSTING_BYTES, fitting};
use crate::rows::RANGE;
pub use crate::survey::{Survey, Surveyed};
use crate::terms::{BlockHead, HeadRef, Term, first_text, heads, walk as term_walk};

pub struct RangeHead {
    pub range: u32,
    pub first: u32,
    pub last: u8,
    pub most: u8,
}

impl RangeHead {
    #[must_use]
    pub fn entries(&self) -> usize {
        usize::from(self.last).saturating_add(1)
    }

    #[must_use]
    pub fn span(&self) -> Range<usize> {
        let start = at(self.first).saturating_mul(PAIR);
        start..start.saturating_add(self.entries().saturating_mul(PAIR))
    }
}

const PAIR: usize = 2;
const HITS: &str = "hits";

pub struct HitsAt {
    container: Arc<Container>,
    hits: Range<u64>,
}

impl HitsAt {
    fn placed(&self, span: &Range<usize>) -> Range<u64> {
        let base = self.hits.start;
        base.saturating_add(wide(span.start))..base.saturating_add(wide(span.end))
    }

    fn lend(&self, io: Io<'_>, span: &Range<usize>, survey: &Survey) -> Result<Loan, Failure> {
        let loan = self.container.lend(io, HITS, self.placed(span))?;
        survey.note_copy(loan.copied());
        survey.note_read();
        Ok(loan)
    }

    fn stretch(&self, io: Io<'_>, span: &Range<usize>, survey: &Survey) -> Result<Vec<u8>, Failure> {
        let bytes = self.container.read(io, HITS, self.placed(span))?;
        survey.add_bytes(wide(bytes.len()));
        survey.note_copy(wide(bytes.len()));
        survey.add_postings(wide(bytes.len() / 2));
        survey.note_read();
        Ok(bytes)
    }

    fn sound(&self, head: &RangeHead, shown: Option<u8>) -> Result<(), Failure> {
        if shown == Some(head.most) { Ok(()) } else { Err(self.container.damaged()) }
    }

    fn range(&self, io: Io<'_>, head: &RangeHead, survey: &Survey) -> Result<Vec<InRange>, Failure> {
        let bytes = self.stretch(io, &head.span(), survey)?;
        let pairs = bytes.as_chunks::<2>().0;
        self.sound(head, pairs.iter().map(|&[_, impact]| impact).max())?;
        Ok(pairs.iter().map(|&[offset, impact]| InRange { offset, impact }).collect())
    }
}

pub struct EntriesAt {
    pub(crate) container: Arc<Container>,
    pub(crate) first: u64,
}

pub struct List {
    pub held: u32,
    pub heads: Vec<RangeHead>,
    pub bytes: Vec<u8>,
    pub origin: Option<HitsAt>,
    pub entries: EntriesAt,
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
        let bytes = self.bytes.get(head.span()).unwrap_or_default();
        bytes.as_chunks::<2>().0.iter().map(|&[offset, impact]| InRange { offset, impact })
    }

    pub fn range(&self, io: Io<'_>, head: &RangeHead, survey: &Survey) -> Result<Vec<InRange>, Failure> {
        self.origin.as_ref().map_or_else(|| Ok(self.hits(head).collect()), |origin| origin.range(io, head, survey))
    }

    pub(crate) fn lend(&self, io: Io<'_>, span: &Range<usize>, survey: &Survey) -> Result<Option<Loan>, Failure> {
        self.origin.as_ref().map(|origin| origin.lend(io, span, survey)).transpose()
    }

    pub(crate) fn within<'a>(&'a self, loan: Option<&'a Loan>, span: &Range<usize>) -> Option<&'a [u8]> {
        match self.origin.as_ref().zip(loan) {
            Some((origin, loan)) => loan.get(&origin.placed(span)),
            None => self.bytes.get(span.clone()),
        }
    }

    pub(crate) fn stretch(&self, io: Io<'_>, span: &Range<usize>, survey: &Survey) -> Result<Option<Vec<u8>>, Failure> {
        self.origin.as_ref().map(|origin| origin.stretch(io, span, survey)).transpose()
    }

    pub(crate) fn sound(&self, head: &RangeHead, shown: Option<u8>) -> Result<(), Failure> {
        self.origin.as_ref().map_or(Ok(()), |origin| origin.sound(head, shown))
    }

    pub(crate) fn rising(&self, entries: &[[u8; 2]]) -> Result<(), Failure> {
        let rising = entries.is_sorted_by(|[one, _], [next, _]| one < next);
        if rising { Ok(()) } else { Err(self.entries.container.damaged()) }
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
    pub(crate) container: Arc<Container>,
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
        if (container.length("terms") > 0 && blocks.is_empty()) || !fitting(&container) {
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
        let list = bounded(&heads, &found, &self.container).map_err(|Damaged| self.container.damaged())?;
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
    let hits = words.container.read(io, HITS, term.hits.clone())?;
    if let Some(survey) = survey {
        survey.add_bytes(wide(heads.len().saturating_add(hits.len())));
        survey.add_postings(wide(hits.len() / 2));
        survey.note_copy(wide(hits.len()));
    }
    decoded(&heads, hits, term, &words.container).map_err(|Damaged| words.container.damaged())
}

fn bounded(heads: &[u8], term: &Term, container: &Arc<Container>) -> Result<List, Damaged> {
    let ParsedHeads { heads: range_heads, length: total } = decoded_heads(heads)?;
    let length = wide(total);
    let held = wide(total / 2);
    let whole = length == term.hits.end.saturating_sub(term.hits.start) && held == u64::from(term.held);
    if !whole {
        return Err(Damaged);
    }
    let origin = HitsAt { container: Arc::clone(container), hits: term.hits.clone() };
    Ok(List { origin: Some(origin), ..listed(term, range_heads, container)? })
}

fn listed(term: &Term, heads: Vec<RangeHead>, container: &Arc<Container>) -> Result<List, Damaged> {
    if !term.hits.start.is_multiple_of(POSTING_BYTES) {
        return Err(Damaged);
    }
    let entries = EntriesAt { container: Arc::clone(container), first: term.hits.start / POSTING_BYTES };
    Ok(List { held: term.held, heads, bytes: Vec::new(), origin: None, entries })
}

fn decoded(heads: &[u8], hits: Vec<u8>, term: &Term, container: &Arc<Container>) -> Result<List, Damaged> {
    let ParsedHeads { heads: range_heads, length: total } = decoded_heads(heads)?;
    let whole = total == hits.len() && wide(total / 2) == u64::from(term.held);
    if !whole {
        return Err(Damaged);
    }
    let sound = range_heads.iter().all(|head| {
        let shown =
            hits.get(head.span()).unwrap_or_default().as_chunks::<2>().0.iter().map(|&[_, impact]| impact).max();
        shown == Some(head.most)
    });
    if !sound {
        return Err(Damaged);
    }
    Ok(List { bytes: hits, ..listed(term, range_heads, container)? })
}

struct ParsedHeads {
    heads: Vec<RangeHead>,
    length: usize,
}

const MOST_RANGE: u32 = u32::MAX / RANGE;
const LEAST_RANGE_HEAD: usize = 3;

fn decoded_heads(heads: &[u8]) -> Result<ParsedHeads, Damaged> {
    let mut reader = Reader::new(heads);
    let mut found: Vec<RangeHead> = Vec::with_capacity(heads.len() / LEAST_RANGE_HEAD);
    let (mut range, mut first) = (0_u32, 0_u32);
    while !reader.is_empty() {
        let step = reader.small()?;
        if step == 0 && !found.is_empty() {
            return Err(Damaged);
        }
        range = range.checked_add(step).filter(|range| *range <= MOST_RANGE).ok_or(Damaged)?;
        let head = RangeHead { range, first, last: reader.byte()?, most: reader.byte()? };
        first = first.checked_add(thin(head.entries())).ok_or(Damaged)?;
        found.push(head);
    }
    Ok(ParsedHeads { heads: found, length: at(first).saturating_mul(PAIR) })
}
