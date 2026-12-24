use std::collections::BTreeSet;

use sift_core::num::thin;
use sift_core::place::{Place, PlaceKind};
use sift_core::words::{MOST_REPEATED, clipped};
use sift_index::texts::Mark;

const MOST_PLACES_SAID: usize = 20;

pub(crate) struct Range {
    pub(crate) first: u32,
    pub(crate) last: u32,
}

pub(crate) fn range(lines: &str) -> Option<Range> {
    let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
    match (first.parse::<u32>(), last.parse::<u32>()) {
        (Ok(first), Ok(last)) => Some(Range { first, last }),
        _ => None,
    }
}

pub(crate) fn place_token(token: &str) -> Option<Place> {
    if let Some(number) = after_number(token, "p") {
        return Some(Place::Page(number));
    }
    if let Some(number) = after_number(token, "s") {
        return Some(Place::Slide(number));
    }
    let named = token.strip_prefix("sheet/")?;
    let rowed = named.rsplit_once('/').and_then(|(name, rows)| Some((name, range(rows)?)));
    let (name, rows) = rowed.unwrap_or((named, Range { first: 1, last: u32::MAX }));
    let sound = !name.is_empty() && rows.first >= 1 && rows.first <= rows.last;
    sound.then(|| Place::Sheet { name: name.to_owned(), first: rows.first, last: rows.last })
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

pub(crate) fn place_range(marks: &[Mark], wanted: &Place) -> Option<Range> {
    let mut found: Option<Range> = None;
    for mark in marks.iter().filter(|mark| mark.block.place.as_ref().is_some_and(|held| wanted.covers(held))) {
        let range = Range { first: mark.block.first_line, last: mark.block.last_line };
        found = Some(match found {
            Some(held) => Range { first: held.first.min(range.first), last: held.last.max(range.last) },
            None => range,
        });
    }
    found
}

pub(crate) fn available(marks: &[Mark]) -> String {
    let mut met = BTreeSet::new();
    let places: Vec<&Place> =
        marks.iter().filter_map(|mark| mark.block.place.as_ref()).filter(|place| met.insert(*place)).collect();
    if places.is_empty() {
        return "no places".to_owned();
    }
    let mut parts = Vec::new();
    let mut at = 0_usize;
    while let Some(place) = places.get(at) {
        at = match place.kind() {
            PlaceKind::Page | PlaceKind::Slide => numbered(&places, at, place.kind(), &mut parts),
            PlaceKind::Sheet => sheeted(&places, at, &mut parts),
        };
    }
    let more = parts.len().saturating_sub(MOST_PLACES_SAID);
    let said: Vec<String> = parts.iter().take(MOST_PLACES_SAID).map(|part| clipped(part, MOST_REPEATED)).collect();
    if more > 0 { format!("{} and {more} more", said.join(", ")) } else { said.join(", ") }
}

fn sheeted(places: &[&Place], start: usize, parts: &mut Vec<String>) -> usize {
    let Some(Place::Sheet { name, first, last }) = places.get(start) else { return start.saturating_add(1) };
    let mut span = Range { first: *first, last: *last };
    let mut end = start.saturating_add(1);
    while let Some(Place::Sheet { name: next, first: from, last: to }) = places.get(end)
        && next == name
    {
        span = Range { first: span.first.min(*from), last: span.last.max(*to) };
        end = end.saturating_add(1);
    }
    parts.push(Place::Sheet { name: name.clone(), first: span.first, last: span.last }.label());
    end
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
