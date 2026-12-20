use std::collections::HashMap;

use sift_core::num::at;
use sift_index::snapshot::Part;
use sift_store::failure::Failure;

use crate::gather::{Asked, Candidate};

pub(crate) struct Span<'a> {
    pub(crate) part: &'a Part,
    pub(crate) scope: u32,
    pub(crate) number: u32,
    pub(crate) content: u32,
    pub(crate) first_line: u32,
    pub(crate) last_line: u32,
    pub(crate) score: f64,
    last_row: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Document {
    scope: u32,
    part: u32,
    content: u32,
}

impl Span<'_> {
    pub(crate) const fn document(&self) -> Document {
        Document { scope: self.scope, part: self.number, content: self.content }
    }
}

pub(crate) fn spans<'a>(asked: &'a Asked<'_>, candidates: &[Candidate]) -> Result<Vec<Span<'a>>, Failure> {
    let mut ordered = candidates.to_vec();
    ordered.sort_by_key(Candidate::at);
    let mut spans: Vec<Span<'a>> = Vec::new();
    for candidate in &ordered {
        let located = asked.part(candidate.scope, candidate.part).zip(asked.held.get(at(candidate.scope)));
        let Some((part, held)) = located else { continue };
        let io = held.collection.io(asked.deadline);
        let Some(place) = part.opened.rows.place(io, candidate.row)? else { continue };
        let joins = |span: &&mut Span<'a>| {
            span.document() == Document { scope: candidate.scope, part: candidate.part, content: place.content }
                && span.last_row.saturating_add(1) == candidate.row
        };
        if let Some(span) = spans.last_mut().filter(joins) {
            span.last_line = span.last_line.max(place.last_line);
            span.score = span.score.max(candidate.score);
            span.last_row = candidate.row;
        } else {
            spans.push(Span {
                part,
                scope: candidate.scope,
                number: candidate.part,
                content: place.content,
                first_line: place.first_line,
                last_line: place.last_line,
                score: candidate.score,
                last_row: candidate.row,
            });
        }
    }
    spans.sort_by(|one, other| {
        let by_place = one.document().cmp(&other.document()).then(one.first_line.cmp(&other.first_line));
        other.score.total_cmp(&one.score).then(by_place)
    });
    let mut met: HashMap<Document, usize> = HashMap::new();
    let mut ranked: Vec<(usize, Span<'a>)> = Vec::new();
    for span in spans {
        let rank = met.entry(span.document()).or_default();
        ranked.push((*rank, span));
        *rank = rank.saturating_add(1);
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    Ok(ranked.into_iter().map(|(_, span)| span).collect())
}

pub(crate) struct Turned<'a> {
    pub(crate) span: Span<'a>,
    pub(crate) phrasings: Vec<u32>,
}

impl Turned<'_> {
    fn absorb(&mut self, span: &Span<'_>, phrasing: u32) {
        self.widen(span.first_line, span.last_line);
        self.include(phrasing);
    }

    fn join(&mut self, other: Self) {
        self.widen(other.span.first_line, other.span.last_line);
        for phrasing in other.phrasings {
            self.include(phrasing);
        }
    }

    fn widen(&mut self, first_line: u32, last_line: u32) {
        self.span.first_line = self.span.first_line.min(first_line);
        self.span.last_line = self.span.last_line.max(last_line);
    }

    fn include(&mut self, phrasing: u32) {
        if !self.phrasings.contains(&phrasing) {
            self.phrasings.push(phrasing);
        }
    }
}

pub(crate) fn interleaved<'a>(lists: Vec<Vec<Span<'a>>>) -> Vec<Turned<'a>> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut queues: Vec<std::vec::IntoIter<Span<'a>>> = lists.into_iter().map(Vec::into_iter).collect();
    let mut turned: Vec<Turned<'a>> = Vec::new();
    for _ in 0..longest {
        for (phrasing, queue) in queues.iter_mut().enumerate() {
            let Some(span) = queue.next() else { continue };
            let phrasing = u32::try_from(phrasing).unwrap_or(u32::MAX);
            turned = placed(turned, span, phrasing);
        }
    }
    turned
}

fn placed<'a>(turned: Vec<Turned<'a>>, span: Span<'a>, phrasing: u32) -> Vec<Turned<'a>> {
    let joins = |turn: &Turned<'a>| {
        turn.span.document() == span.document()
            && turn.span.first_line <= span.last_line
            && span.first_line <= turn.span.last_line
    };
    let Some(first_at) = turned.iter().position(joins) else {
        let mut fresh = turned;
        fresh.push(Turned { span, phrasings: vec![phrasing] });
        return fresh;
    };
    let mut rest = turned;
    let mut first = rest.remove(first_at);
    first.absorb(&span, phrasing);
    let (joined, mut kept): (Vec<_>, Vec<_>) = rest.into_iter().partition(joins);
    for other in joined {
        first.join(other);
    }
    kept.insert(first_at, first);
    kept
}
