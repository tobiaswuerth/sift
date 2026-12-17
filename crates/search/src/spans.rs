use std::collections::HashMap;

use sift_core::num::at;
use sift_index::snapshot::{Part, Snapshot};

use crate::gather::Candidate;

pub(crate) struct Span<'a> {
    pub(crate) part: &'a Part,
    pub(crate) number: u32,
    pub(crate) content: u32,
    pub(crate) first_line: u32,
    pub(crate) last_line: u32,
    pub(crate) score: f64,
    last_row: u32,
}

pub(crate) fn spans<'a>(snapshot: &'a Snapshot, candidates: &[Candidate]) -> Vec<Span<'a>> {
    let mut ordered = candidates.to_vec();
    ordered.sort_by(|one, other| one.part.cmp(&other.part).then(one.row.cmp(&other.row)));
    let mut spans: Vec<Span<'a>> = Vec::new();
    let placed = ordered.iter().filter_map(|candidate| {
        let part = snapshot.parts().get(at(candidate.part))?;
        Some((candidate, part, part.opened.lexicon.place(candidate.row)?))
    });
    for (candidate, part, place) in placed {
        let joins = |span: &&mut Span<'a>| {
            span.number == candidate.part && span.content == place.content && span.last_row + 1 == candidate.row
        };
        if let Some(span) = spans.last_mut().filter(joins) {
            span.last_line = span.last_line.max(place.last_line);
            span.score = span.score.max(candidate.score);
            span.last_row = candidate.row;
        } else {
            spans.push(Span {
                part,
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
        let by_place = one.number.cmp(&other.number).then(one.first_line.cmp(&other.first_line));
        other.score.total_cmp(&one.score).then(by_place)
    });
    let mut met: HashMap<(u32, u32), usize> = HashMap::new();
    let mut ranked: Vec<(usize, Span<'a>)> = Vec::new();
    for span in spans {
        let rank = met.entry((span.number, span.content)).or_default();
        ranked.push((*rank, span));
        *rank += 1;
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, span)| span).collect()
}
