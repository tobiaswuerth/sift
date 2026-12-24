use sift_core::place::Place;
use sift_core::text::Kind;
use sift_index::texts::Mark;

use crate::answer::total;

const MARKED_PREFIX: &str = "~ ";

pub(crate) struct Quote {
    pub(crate) number: u32,
    pub(crate) text: String,
    pub(crate) held: usize,
    pub(crate) marked: bool,
}

struct PlaceSpan<'a> {
    place: &'a Place,
    first: u32,
    last: u32,
    marked: bool,
}

struct Headline<'a> {
    mark: usize,
    level: u8,
    start: u32,
    title: &'a str,
}

pub(crate) fn outline(marks: &[Mark], end: u32, first: u32, last: u32) -> Vec<Quote> {
    let mut entries = place_quotes(marks, first, last);
    entries.extend(heading_quotes(marks, end, first, last));
    entries.sort_by_key(|quote| quote.number);
    entries
}

fn place_quotes(marks: &[Mark], first: u32, last: u32) -> Vec<Quote> {
    let mut spans: Vec<PlaceSpan<'_>> = Vec::new();
    for mark in marks {
        let Some(place) = mark.block.place.as_ref() else { continue };
        let same = spans.last_mut().filter(|span| span.place == place);
        if let Some(span) = same {
            span.last = span.last.max(mark.block.last_line);
            span.marked |= mark.block.marked;
        } else {
            spans.push(PlaceSpan {
                place,
                first: mark.block.first_line,
                last: mark.block.last_line,
                marked: mark.block.marked,
            });
        }
    }
    let within = |span: &&PlaceSpan<'_>| span.first >= first && span.first <= last;
    spans
        .iter()
        .filter(within)
        .map(|span| {
            let text = format!("{}-{} {}", span.first, span.last, span.place.label());
            Quote { number: span.first, held: text.len(), text, marked: span.marked }
        })
        .collect()
}

fn heading_quotes(marks: &[Mark], end: u32, first: u32, last: u32) -> Vec<Quote> {
    let headings: Vec<Headline<'_>> = marks
        .iter()
        .enumerate()
        .filter_map(|(mark, held)| {
            let Kind::Heading(level) = held.block.kind else { return None };
            Some(Headline { mark, level, start: held.block.first_line, title: held.title.as_str() })
        })
        .collect();
    let mut entries = Vec::new();
    for (place, heading) in headings.iter().enumerate() {
        let start = heading.start;
        if start < first || start > last {
            continue;
        }
        let next = headings.iter().skip(place.saturating_add(1)).find(|other| other.level <= heading.level);
        let until = next.map_or(end, |next| next.start.saturating_sub(1));
        let own = marks.iter().skip(heading.mark).take_while(|mark| mark.block.first_line <= until);
        let marked = own.into_iter().any(|mark| mark.block.marked);
        let text = format!("{start}-{until} {} {}", "#".repeat(usize::from(heading.level)), heading.title);
        entries.push(Quote { number: start, held: text.len(), text, marked });
    }
    entries
}

pub(crate) struct LineShown {
    pub(crate) number: u32,
    pub(crate) text: String,
    pub(crate) held: usize,
}

pub(crate) fn shown_by_line(entries: Vec<Quote>) -> Vec<LineShown> {
    let mut shown: Vec<LineShown> = Vec::new();
    for Quote { number, text, held, marked } in entries {
        let text = if marked { format!("{MARKED_PREFIX}{text}") } else { text };
        if let Some(same) = shown.last_mut().filter(|line| line.number == number) {
            same.text.push('\n');
            same.text.push_str(&text);
            same.held = total([same.held, 1, held]);
        } else {
            shown.push(LineShown { number, text, held });
        }
    }
    shown
}
