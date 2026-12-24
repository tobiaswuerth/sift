use std::collections::HashMap;

use sift_core::num::at;
use sift_core::place::Place;
use sift_core::time::Deadline;
use sift_index::rows::Keyed;
use sift_index::snapshot::Part;

use crate::asked::{Asked, Tardy};
use crate::gather::Candidate;

pub(crate) struct Matched<'a> {
    pub(crate) part: &'a Part,
    pub(crate) scope: u32,
    pub(crate) number: u32,
    pub(crate) content: u32,
    pub(crate) first_line: u32,
    pub(crate) last_line: u32,
    pub(crate) first_place: Option<Place>,
    pub(crate) last_place: Option<Place>,
    pub(crate) marked: bool,
    pub(crate) score: f64,
    pub(crate) focus: Focus,
    last_row: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Focus {
    pub(crate) first_line: u32,
    pub(crate) from: u32,
    pub(crate) last_line: u32,
    pub(crate) to: u32,
}

pub(crate) struct Spanned<'a> {
    pub(crate) matched: Vec<Matched<'a>>,
    pub(crate) whole: bool,
}

struct ReadRow<'a> {
    candidate: Candidate,
    part: &'a Part,
    keyed: Keyed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Document {
    scope: u32,
    part: u32,
    content: u32,
}

impl Matched<'_> {
    pub(crate) const fn document(&self) -> Document {
        Document { scope: self.scope, part: self.number, content: self.content }
    }
}

fn entered<'a>(asked: &'a Asked<'_>, until: Deadline, candidate: &Candidate) -> Result<Option<ReadRow<'a>>, Tardy> {
    let spot = asked.part(candidate.scope, candidate.part).zip(asked.held.get(at(candidate.scope)));
    let Some((part, owner)) = spot else { return Ok(None) };
    let entry = part.opened.rows.entry(owner.io(until), candidate.row);
    let keyed = asked.readable(candidate.scope, entry)?.flatten();
    Ok(keyed.map(|keyed| ReadRow { candidate: *candidate, part, keyed }))
}

pub(crate) fn spans<'a>(asked: &'a Asked<'_>, until: Deadline, candidates: &[Candidate]) -> Spanned<'a> {
    let mut read = Vec::with_capacity(candidates.len());
    let mut whole = true;
    for candidate in candidates {
        whole = whole && entered(asked, until, candidate).map(|found| read.extend(found)).is_ok();
    }
    read.sort_by_key(|each| each.candidate.at());
    Spanned { matched: ranked(joined(read)), whole }
}

fn joined(read: Vec<ReadRow<'_>>) -> Vec<Matched<'_>> {
    let mut spans: Vec<Matched<'_>> = Vec::new();
    for ReadRow { candidate, part, keyed } in read {
        let row_span = keyed.span;
        let document = Document { scope: candidate.scope, part: candidate.part, content: row_span.content };
        let joins = |existing: &&mut Matched<'_>| {
            existing.document() == document && existing.last_row.saturating_add(1) == candidate.row
        };
        let focus = Focus {
            first_line: row_span.first_line,
            from: row_span.from,
            last_line: row_span.last_line,
            to: row_span.to,
        };
        if let Some(existing) = spans.last_mut().filter(joins) {
            widen(existing, &keyed, row_span.last_line);
            if candidate.score > existing.score {
                existing.score = candidate.score;
                existing.focus = focus;
            }
            existing.last_row = candidate.row;
        } else {
            spans.push(Matched {
                part,
                scope: candidate.scope,
                number: candidate.part,
                content: row_span.content,
                first_line: row_span.first_line,
                last_line: row_span.last_line,
                first_place: keyed.touched.first,
                last_place: keyed.touched.last,
                marked: keyed.marked,
                score: candidate.score,
                focus,
                last_row: candidate.row,
            });
        }
    }
    spans
}

fn ranked(mut spans: Vec<Matched<'_>>) -> Vec<Matched<'_>> {
    spans.sort_by(|one, other| {
        let by_place = one.document().cmp(&other.document()).then(one.first_line.cmp(&other.first_line));
        other.score.total_cmp(&one.score).then(by_place)
    });
    let mut met: HashMap<Document, usize> = HashMap::new();
    let mut ranked: Vec<(usize, Matched<'_>)> = Vec::new();
    for span in spans {
        let rank = met.entry(span.document()).or_default();
        ranked.push((*rank, span));
        *rank = rank.saturating_add(1);
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, span)| span).collect()
}

fn widen(held: &mut Matched<'_>, keyed: &Keyed, last_line: u32) {
    held.last_line = held.last_line.max(last_line);
    held.last_place.clone_from(&keyed.touched.last);
    held.marked |= keyed.marked;
}

pub(crate) struct Turned<'a> {
    pub(crate) span: Matched<'a>,
    pub(crate) phrasings: Vec<u32>,
}

impl Turned<'_> {
    fn absorb(&mut self, span: &Matched<'_>, phrasing: u32) {
        self.widen(span);
        self.include(phrasing);
    }

    fn join(&mut self, other: Self) {
        let Turned { span, phrasings } = other;
        self.widen(&span);
        for phrasing in phrasings {
            self.include(phrasing);
        }
    }

    fn widen(&mut self, span: &Matched<'_>) {
        if span.first_line < self.span.first_line {
            self.span.first_line = span.first_line;
            self.span.first_place.clone_from(&span.first_place);
        }
        if span.last_line > self.span.last_line {
            self.span.last_line = span.last_line;
            self.span.last_place.clone_from(&span.last_place);
        }
        self.span.marked |= span.marked;
    }

    fn include(&mut self, phrasing: u32) {
        if !self.phrasings.contains(&phrasing) {
            self.phrasings.push(phrasing);
        }
    }
}

pub(crate) fn interleaved<'a>(lists: Vec<Vec<Matched<'a>>>) -> Vec<Turned<'a>> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut queues: Vec<std::vec::IntoIter<Matched<'a>>> = lists.into_iter().map(Vec::into_iter).collect();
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

fn placed<'a>(turned: Vec<Turned<'a>>, span: Matched<'a>, phrasing: u32) -> Vec<Turned<'a>> {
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
