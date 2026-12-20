use sift_core::num::{at, thin};
use sift_core::place::{Place, PlaceKind};
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_core::words::{folded, forms};
use sift_index::collection::retried;
use sift_index::snapshot::Snapshot;
use sift_index::texts::Mark;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::{Lines, Refusal, Scope};
use crate::fields::{chosen, unknown};
use crate::lack::{Blamed, lack, refused};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Lines,
    Outline,
    Find(String),
}

struct Located<'a> {
    name: &'a str,
    path: &'a str,
    first: u32,
    last: u32,
}

struct Wished<'a> {
    name: &'a str,
    path: &'a str,
    base: &'a str,
    first: u32,
    last: u32,
    place: Option<Place>,
}

struct Looked {
    entry: Option<Entry>,
    place: Option<Place>,
}

impl Located<'_> {
    fn at(&self, first: u32, last: u32) -> String {
        format!("{}/{}:{first}-{last}", self.name, self.path)
    }
}

#[derive(Clone, Copy)]
pub struct Excerpt<'a> {
    pub shape: &'a View,
    pub size: usize,
    pub fields: &'a [String],
}

const MARKED_PREFIX: &str = "~ ";

struct Quote {
    number: u32,
    text: String,
    marked: bool,
}

struct Range {
    first: u32,
    last: u32,
}

struct PlaceSpan<'a> {
    place: &'a Place,
    first: u32,
    last: u32,
    marked: bool,
}

pub fn read(scopes: &[Scope], pointer: &str, wanted: Excerpt<'_>, deadline: Deadline) -> Result<Lines, Refusal> {
    if let Some(missing) = unknown(scopes, wanted.fields, deadline)? {
        return Err(Refusal::Request(missing));
    }
    let blamed = Blamed { scopes, deadline };
    retried(|| excerpted(scopes, pointer, wanted, deadline), |lines| blamed.forsaken(&refused(lines)))
}

fn excerpted(scopes: &[Scope], pointer: &str, wanted: Excerpt<'_>, deadline: Deadline) -> Result<Lines, Refusal> {
    let size = wanted.size;
    let wished = pointed(pointer).ok_or_else(|| Refusal::Pointer(pointer.to_owned()))?;
    let target = if wished.place.is_some() { wished.base } else { wished.path };
    let unknown = || Refusal::Unknown(format!("{}/{}", wished.name, target));
    let scope = scopes.iter().find(|scope| scope.name == wished.name).ok_or_else(unknown)?;
    let snapshot = scope.collection.snapshot();
    let io = scope.collection.io(deadline);
    let Looked { entry, place } = looked(&snapshot, io, &wished)?;
    let lacking_whole = entry.is_none() && snapshot.manifest().catalogs.is_empty();
    if lacking_whole && let Some(reason) = lack(&snapshot) {
        return Err(Refusal::Lacking { pointer: format!("{}/{}", wished.name, target), reason });
    }
    let path = entry.as_ref().map_or(target, |entry| entry.path.as_str());
    unread(&wished, path, entry.as_ref())?;
    let hash = entry.as_ref().and_then(|entry| entry.state.content());
    let placed = match hash {
        Some(hash) => snapshot.place(io, hash)?,
        None => None,
    };
    let located = placed.and_then(|seat| Some((snapshot.parts().get(at(seat.part))?, seat.content)));
    let lacking = || {
        let told = |reason: String| Refusal::Lacking { pointer: format!("{}/{}", wished.name, path), reason };
        hash.and_then(|_| lack(&snapshot)).map_or_else(unknown, told)
    };
    let (part, number) = located.ok_or_else(lacking)?;
    let texts = &part.opened.texts;
    let content = texts.content(io, number)?.ok_or_else(unknown)?;
    let marks = texts.marks(io, &content)?;
    let range = match &place {
        Some(place) => place_range(&marks, place)
            .ok_or_else(|| Refusal::Place { pointer: pointer.to_owned(), available: available(&marks) })?,
        None => line_range(&wished, content.lines, pointer)?,
    };
    let here = Located { name: wished.name, path, first: range.first, last: range.last };
    let numbered = |from: u32, to: u32| texts.lines(io, number, from, to).map(|lines| numbering(from, lines, &marks));
    let entries: Vec<Quote> = match wanted.shape {
        View::Lines => numbered(here.first, range.last.min(here.first.saturating_add(thin(size).saturating_add(1))))?,
        View::Outline => outline(&marks, content.lines, here.first, range.last),
        View::Find(text) => {
            let sought = sought(text)?;
            found(&numbered(here.first, range.last)?, &sought)
        }
    };
    let fields = if wanted.fields.is_empty() { Vec::new() } else { chosen(texts.fields(io, &content)?, wanted.fields) };
    Ok(Lines { fields, ..filled(&here, entries, size) })
}

fn looked(snapshot: &Snapshot, io: Io<'_>, wished: &Wished<'_>) -> Result<Looked, Failure> {
    let exact = held(snapshot, io, wished.path)?;
    let had_exact = exact.is_some();
    let entry = if had_exact {
        exact
    } else if wished.place.is_some() {
        held(snapshot, io, wished.base)?
    } else {
        None
    };
    let place = if had_exact { None } else { wished.place.clone() };
    Ok(Looked { entry, place })
}

fn unread(wished: &Wished<'_>, path: &str, entry: Option<&Entry>) -> Result<(), Refusal> {
    if let Some(State::Failed { reason, .. }) = entry.map(|entry| &entry.state) {
        return Err(Refusal::Unread { pointer: format!("{}/{}", wished.name, path), reason: reason.clone() });
    }
    Ok(())
}

fn line_range(wished: &Wished<'_>, lines: u32, pointer: &str) -> Result<Range, Refusal> {
    let end = wished.last.min(lines);
    if wished.first > end {
        return Err(Refusal::Past { pointer: pointer.to_owned(), last: lines });
    }
    Ok(Range { first: wished.first, last: end })
}

fn numbering(first: u32, lines: Vec<String>, marks: &[Mark]) -> Vec<Quote> {
    let marked = line_marks(marks, first, lines.len());
    (first..).zip(lines).zip(marked).map(|((number, text), marked)| Quote { number, text, marked }).collect()
}

fn line_marks(marks: &[Mark], first: u32, count: usize) -> Vec<bool> {
    let mut found = Vec::with_capacity(count);
    let mut at = 0_usize;
    for number in (first..).take(count) {
        while marks.get(at).is_some_and(|mark| mark.block.last_line < number) {
            at = at.saturating_add(1);
        }
        let marked = marks.get(at).is_some_and(|mark| mark.block.marked && mark.block.first_line <= number);
        found.push(marked);
    }
    found
}

fn sought(text: &str) -> Result<String, Refusal> {
    let sought = folded(text.trim());
    if sought.is_empty() {
        return Err(Refusal::Request("`find` holds no text: give the text to find".to_owned()));
    }
    Ok(sought)
}

fn found(lines: &[Quote], sought: &str) -> Vec<Quote> {
    let matching = lines.iter().filter(|line| folded(&line.text).contains(sought));
    matching
        .map(|line| Quote { number: line.number, text: format!("{}: {}", line.number, line.text), marked: line.marked })
        .collect()
}

fn outline(marks: &[Mark], end: u32, first: u32, last: u32) -> Vec<Quote> {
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
        .map(|span| Quote {
            number: span.first,
            text: format!("{}-{} {}", span.first, span.last, span.place.label()),
            marked: span.marked,
        })
        .collect()
}

fn heading_quotes(marks: &[Mark], end: u32, first: u32, last: u32) -> Vec<Quote> {
    let headings: Vec<(u8, u32, &str)> = marks
        .iter()
        .filter_map(|mark| {
            let Kind::Heading(level) = mark.block.kind else { return None };
            Some((level, mark.block.first_line, mark.title.as_str()))
        })
        .collect();
    let mut entries = Vec::new();
    for (place, (level, start, title)) in headings.iter().enumerate() {
        if *start < first || *start > last {
            continue;
        }
        let next = headings.iter().skip(place.saturating_add(1)).find(|(other, _, _)| other <= level);
        let until = next.map_or(end, |(_, line, _)| line.saturating_sub(1));
        let text = format!("{start}-{until} {} {title}", "#".repeat(usize::from(*level)));
        let marked = marks
            .iter()
            .any(|mark| mark.block.marked && mark.block.first_line <= until && mark.block.last_line >= *start);
        entries.push(Quote { number: *start, text, marked });
    }
    entries
}

fn displayed(line: Quote) -> String {
    let Quote { text, marked, .. } = line;
    if marked { format!("{MARKED_PREFIX}{text}") } else { text }
}

fn filled(here: &Located<'_>, entries: Vec<Quote>, size: usize) -> Lines {
    let mut taken = 0_usize;
    let mut kept = Vec::new();
    let mut rest = None;
    let mut last_number = here.first;
    for line in entries {
        let number = line.number;
        let shown = displayed(line);
        if !kept.is_empty() && taken.saturating_add(shown.len()) >= size {
            rest = Some(here.at(number, here.last));
            break;
        }
        taken = taken.saturating_add(shown.len()).saturating_add(1);
        last_number = number;
        kept.push(shown);
    }
    let end = if rest.is_some() { last_number } else { here.last };
    Lines { at: here.at(here.first, end), text: kept.join("\n"), rest, fields: Vec::new() }
}

fn held(snapshot: &Snapshot, io: Io<'_>, path: &str) -> Result<Option<Entry>, Failure> {
    for form in std::iter::once(path.to_owned()).chain(forms(path)) {
        if let Some(entry) = snapshot.catalog().get(io, &form)? {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

fn pointed(pointer: &str) -> Option<Wished<'_>> {
    let (name, rest) = pointer.split_once('/')?;
    let (path, range) = match rest.rsplit_once(':') {
        Some((path, lines)) => (path, range(lines)?),
        None => (rest, Range { first: 1, last: u32::MAX }),
    };
    let split = path.rsplit_once('#').and_then(|(base, suffix)| Some((base, place_token(suffix)?)));
    let (base, place) = split.map_or((path, None), |(base, place)| (base, Some(place)));
    let sound = !name.is_empty() && !path.is_empty() && !base.is_empty() && range.first >= 1;
    (sound && range.first <= range.last).then_some(Wished {
        name,
        path,
        base,
        first: range.first,
        last: range.last,
        place,
    })
}

fn range(lines: &str) -> Option<Range> {
    let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
    match (first.parse::<u32>(), last.parse::<u32>()) {
        (Ok(first), Ok(last)) => Some(Range { first, last }),
        _ => None,
    }
}

fn place_token(token: &str) -> Option<Place> {
    if let Some(number) = after_number(token, "p") {
        return Some(Place::Page(number));
    }
    if let Some(number) = after_number(token, "s") {
        return Some(Place::Slide(number));
    }
    let name = token.strip_prefix("sheet/")?;
    (!name.is_empty()).then(|| Place::Sheet(name.to_owned()))
}

fn after_number(token: &str, prefix: &str) -> Option<u32> {
    let rest = token.strip_prefix(prefix)?;
    if rest.is_empty() || !rest.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut number = 0_u32;
    for byte in rest.bytes() {
        let digit = u32::from(byte.wrapping_sub(b'0'));
        number = number.checked_mul(10)?.checked_add(digit)?;
    }
    Some(number)
}

fn place_range(marks: &[Mark], wanted: &Place) -> Option<Range> {
    let mut found: Option<Range> = None;
    for mark in marks.iter().filter(|mark| mark.block.place.as_ref() == Some(wanted)) {
        let range = Range { first: mark.block.first_line, last: mark.block.last_line };
        found = Some(match found {
            Some(held) => Range { first: held.first.min(range.first), last: held.last.max(range.last) },
            None => range,
        });
    }
    found
}

fn available(marks: &[Mark]) -> String {
    let mut places: Vec<&Place> = Vec::new();
    for mark in marks {
        if let Some(place) = mark.block.place.as_ref()
            && !places.contains(&place)
        {
            places.push(place);
        }
    }
    if places.is_empty() {
        return "no places".to_owned();
    }
    let mut parts = Vec::new();
    let mut at = 0_usize;
    while let Some(place) = places.get(at) {
        at = match place.kind() {
            PlaceKind::Page | PlaceKind::Slide => numbered(&places, at, place.kind(), &mut parts),
            PlaceKind::Sheet => {
                parts.push(place.label());
                at.saturating_add(1)
            }
        };
    }
    parts.join(", ")
}

fn numbered(places: &[&Place], start: usize, kind: PlaceKind, parts: &mut Vec<String>) -> usize {
    let first = places.get(start).and_then(|place| place.number()).unwrap_or(0);
    let mut end = start;
    while let Some(place) = places.get(end) {
        let offset = thin(end.saturating_sub(start));
        let expected = first.saturating_add(offset);
        if place.kind() != kind || place.number() != Some(expected) {
            break;
        }
        end = end.saturating_add(1);
    }
    let last = places.get(end.saturating_sub(1)).and_then(|place| place.number()).unwrap_or(first);
    let mark = if kind == PlaceKind::Page { "p" } else { "s" };
    let shown = if first == last { format!("{mark}{first}") } else { format!("{mark}{first}-{mark}{last}") };
    parts.push(shown);
    end
}
