use sift_core::num::{at, thin};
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
use crate::fields::chosen;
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

struct Quote {
    number: u32,
    text: String,
}

struct Range {
    first: u32,
    last: u32,
}

pub fn read(scopes: &[Scope], pointer: &str, wanted: Excerpt<'_>, deadline: Deadline) -> Result<Lines, Refusal> {
    let blamed = Blamed { scopes, deadline };
    retried(|| excerpted(scopes, pointer, wanted, deadline), |lines| blamed.forsaken(&refused(lines)))
}

fn excerpted(scopes: &[Scope], pointer: &str, wanted: Excerpt<'_>, deadline: Deadline) -> Result<Lines, Refusal> {
    let size = wanted.size;
    let wished = pointed(pointer).ok_or_else(|| Refusal::Pointer(pointer.to_owned()))?;
    let unknown = || Refusal::Unknown(format!("{}/{}", wished.name, wished.path));
    let scope = scopes.iter().find(|scope| scope.name == wished.name).ok_or_else(unknown)?;
    let snapshot = scope.collection.snapshot();
    let entry = held(&snapshot, scope.collection.io(deadline), wished.path)?;
    if entry.is_none()
        && snapshot.manifest().catalogs.is_empty()
        && let Some(reason) = lack(&snapshot)
    {
        let said = format!("{}/{}", wished.name, wished.path);
        return Err(Refusal::Lacking { pointer: said, reason });
    }
    let path = entry.as_ref().map_or(wished.path, |entry| entry.path.as_str());
    if let Some(State::Failed { reason, .. }) = entry.as_ref().map(|entry| &entry.state) {
        return Err(Refusal::Unread { pointer: format!("{}/{path}", wished.name), reason: reason.clone() });
    }
    let hash = entry.as_ref().and_then(|entry| entry.state.content());
    let io = scope.collection.io(deadline);
    let placed = match hash {
        Some(hash) => snapshot.place(io, hash)?,
        None => None,
    };
    let located = placed.and_then(|seat| Some((snapshot.parts().get(at(seat.part))?, seat.content)));
    let lacking = || {
        let told = |reason: String| Refusal::Lacking { pointer: format!("{}/{path}", wished.name), reason };
        hash.and_then(|_| lack(&snapshot)).map_or_else(unknown, told)
    };
    let (part, number) = located.ok_or_else(lacking)?;
    let texts = &part.opened.texts;
    let content = texts.content(io, number)?.ok_or_else(unknown)?;
    let end = wished.last.min(content.lines);
    if wished.first > end {
        return Err(Refusal::Pointer(pointer.to_owned()));
    }
    let here = Located { name: wished.name, path, first: wished.first, last: end };
    let numbered = |from: u32, to: u32| texts.lines(io, number, from, to).map(|lines| numbering(from, lines));
    let entries: Vec<Quote> = match wanted.shape {
        View::Lines => numbered(here.first, end.min(here.first.saturating_add(thin(size).saturating_add(1))))?,
        View::Outline => outline(&texts.marks(io, &content)?, content.lines, here.first, end),
        View::Find(text) => {
            let sought = sought(text)?;
            found(&numbered(here.first, end)?, &sought)
        }
    };
    let fields = if wanted.fields.is_empty() { Vec::new() } else { chosen(texts.fields(io, &content)?, wanted.fields) };
    Ok(Lines { fields, ..filled(&here, entries, size) })
}

fn numbering(first: u32, lines: Vec<String>) -> Vec<Quote> {
    (first..).zip(lines).map(|(number, text)| Quote { number, text }).collect()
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
    matching.map(|line| Quote { number: line.number, text: format!("{}: {}", line.number, line.text) }).collect()
}

fn outline(marks: &[Mark], end: u32, first: u32, last: u32) -> Vec<Quote> {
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
        entries.push(Quote { number: *start, text });
    }
    entries
}

fn filled(here: &Located<'_>, entries: Vec<Quote>, size: usize) -> Lines {
    let mut taken = 0_usize;
    let mut kept = Vec::new();
    let mut rest = None;
    for line in entries {
        if !kept.is_empty() && taken.saturating_add(line.text.len()) >= size {
            rest = Some(here.at(line.number, here.last));
            break;
        }
        taken = taken.saturating_add(line.text.len()).saturating_add(1);
        kept.push(line);
    }
    let end = rest.as_ref().map_or(here.last, |_| kept.last().map_or(here.first, |line| line.number));
    let text: Vec<String> = kept.into_iter().map(|line| line.text).collect();
    Lines { at: here.at(here.first, end), text: text.join("\n"), rest, fields: Vec::new() }
}

fn held(snapshot: &Snapshot, io: Io<'_>, path: &str) -> Result<Option<Entry>, Failure> {
    for form in std::iter::once(path.to_owned()).chain(forms(path)) {
        if let Some(entry) = snapshot.catalog().get(io, &form)? {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

fn pointed(pointer: &str) -> Option<Located<'_>> {
    let (name, rest) = pointer.split_once('/')?;
    let ranged = rest.rsplit_once(':').and_then(|(path, lines)| Some((path, range(lines)?)));
    let (path, Range { first, last }) = ranged.unwrap_or((rest, Range { first: 1, last: u32::MAX }));
    (!name.is_empty() && first >= 1 && first <= last).then_some(Located { name, path, first, last })
}

fn range(lines: &str) -> Option<Range> {
    let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
    match (first.parse::<u32>(), last.parse::<u32>()) {
        (Ok(first), Ok(last)) => Some(Range { first, last }),
        _ => None,
    }
}
