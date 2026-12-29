use std::cell::RefCell;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::num::{at, thin};
use sift_core::place::Place;
use sift_core::words::{folded, forms};
use sift_index::collection::retried;
use sift_index::snapshot::Snapshot;
use sift_index::texts::Mark;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::records::{PageOutcome, PagedDocument};

use crate::answer::{Lines, Scope, VersionShown, fields_cost, total};
use crate::asked::Pinned;
use crate::cut::{CutLine, CutText};
use crate::fields::chosen;
use crate::known::Known;
use crate::lack::{Blamed, lack, refused};
use crate::outline::{LineShown, Quote, outline, shown_by_line};
use crate::placed::{Range, available, place_range, place_token, range};
use crate::refusal::{LinesHeld, Refusal, check_fields};
use crate::versions::version_shown;

const LEAST_SHOWN: usize = 64;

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
    version: VersionShown,
}

struct Wished<'a> {
    name: &'a str,
    path: &'a str,
    base: &'a str,
    first: u32,
    last: u32,
    place: Option<Place>,
}

impl Wished<'_> {
    fn past(&self, path: &str, held: LinesHeld) -> Refusal {
        Refusal::Past { pointer: format!("{}/{path}", self.name), held }
    }

    fn unheld(&self, pointer: &str, target: &str) -> Refusal {
        let unranged = self.last == u32::MAX && target.contains(':');
        if unranged {
            Refusal::Pointer(pointer.to_owned())
        } else {
            Refusal::Unknown(format!("{}/{target}", self.name))
        }
    }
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

pub fn read(scopes: &[Scope], pointer: &str, wanted: Excerpt<'_>) -> Result<Lines, Refusal> {
    check_fields(wanted.fields)?;
    let blamed = Blamed { scopes };
    let attempt = || {
        let held: Vec<Pinned> = scopes.iter().map(Pinned::of).collect();
        refuse_unknown(&held, pointer, wanted.fields)?;
        excerpted(&held, pointer, wanted)
    };
    retried(attempt, |lines| blamed.forsaken(&refused(lines)))
}

fn refuse_unknown(held: &[Pinned], pointer: &str, fields: &[String]) -> Result<(), Refusal> {
    let name = pointed(pointer).map(|wished| wished.name);
    let failed: RefCell<Option<Failure>> = RefCell::new(None);
    let missed = |scope: u32, failure: &Failure| {
        if held.get(at(scope)).map(|pinned| pinned.name.as_str()) == name {
            failed.replace(Some(failure.clone()));
        }
    };
    let known = Known { held, alone: true, missed: &missed };
    let unknown = known.unknown(fields).filter(|_| known.decisive());
    if let Some(failure) = failed.take() {
        return Err(Refusal::Store(failure));
    }
    unknown.map_or(Ok(()), |told| Err(Refusal::Request(told)))
}

fn excerpted(held: &[Pinned], pointer: &str, wanted: Excerpt<'_>) -> Result<Lines, Refusal> {
    let size = wanted.size;
    let wished = pointed(pointer).ok_or_else(|| Refusal::Pointer(pointer.to_owned()))?;
    let target = if wished.place.is_some() { wished.base } else { wished.path };
    let unknown = || wished.unheld(pointer, target);
    let pinned = held.iter().find(|pinned| pinned.name == wished.name).ok_or_else(unknown)?;
    let (snapshot, io) = (&pinned.snapshot, pinned.io());
    let Looked { entry, place } = looked(snapshot, io, &wished)?;
    if entry.is_none() {
        refuse_absent(snapshot, io, &wished, target)?;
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
        hash.and_then(|_| lack(snapshot)).map_or_else(unknown, told)
    };
    let (part, number) = located.ok_or_else(lacking)?;
    let texts = &part.opened.texts;
    let content = texts.content(io, number)?.ok_or_else(unknown)?;
    let marks = texts.marks(io, &content)?;
    if marks.is_empty() {
        return Err(wished.past(path, textless(snapshot, io, &content.hash)?));
    }
    let range = match &place {
        Some(place) => within_place(&wished, place_range(&marks, place), pointer)
            .unwrap_or_else(|| Err(Refusal::Place { pointer: pointer.to_owned(), available: available(&marks) }))?,
        None => line_range(&wished, content.lines, pointer)?,
    };
    let version = version_shown(snapshot, io, &content.hash, [path])?;
    let here = Located { name: wished.name, path, first: range.first, last: range.last, version };
    let numbered = |from: u32, to: u32| texts.lines(io, number, from, to).map(|lines| numbering(from, lines, &marks));
    let entries: Vec<Quote> = match wanted.shape {
        View::Lines => numbered(here.first, range.last.min(here.first.saturating_add(thin(size).saturating_add(1))))?,
        View::Outline => outline(&marks, content.lines, here.first, range.last),
        View::Find(text) => {
            let sought = sought(text)?;
            found(&numbered(here.first, range.last)?, &sought)
        }
    };
    let values = if wanted.fields.is_empty() { Vec::new() } else { texts.fields(io, &content)? };
    Ok(filled(&here, entries, wanted, values))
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

fn refuse_absent(snapshot: &Snapshot, io: Io<'_>, wished: &Wished<'_>, target: &str) -> Result<(), Refusal> {
    if snapshot.manifest().listed.documents > 0 {
        for path in [wished.path, wished.base] {
            if snapshot.holds().get(io, path)?.is_some() {
                return Err(wished.past(path, LinesHeld::ToBeRead));
            }
        }
    }
    let lacks = Some(snapshot).filter(|snapshot| snapshot.manifest().catalogs.is_empty()).and_then(lack);
    lacks.map_or(Ok(()), |reason| Err(Refusal::Lacking { pointer: format!("{}/{target}", wished.name), reason }))
}

fn unread(wished: &Wished<'_>, path: &str, entry: Option<&Entry>) -> Result<(), Refusal> {
    if let Some(State::Failed { reason, .. }) = entry.map(|entry| &entry.state) {
        return Err(Refusal::Unread { pointer: format!("{}/{}", wished.name, path), reason: reason.clone() });
    }
    Ok(())
}

fn textless(snapshot: &Snapshot, io: Io<'_>, content: &ContentHash) -> Result<LinesHeld, Failure> {
    let Some(row) = snapshot.pages().document(io, content)? else { return Ok(LinesHeld::Nothing) };
    let PagedDocument { read, cut, refused, owed, .. } = row;
    if owed > 0 {
        return Ok(LinesHeld::PagesUnread(owed));
    }
    if refused > 0 {
        let records = snapshot.pages().records(io, content)?;
        let refusal = |outcome| if let PageOutcome::Refused { reason, .. } = outcome { Some(reason) } else { None };
        let first = records.into_iter().find_map(|record| refusal(record.outcome));
        return Ok(LinesHeld::PagesRefused { pages: refused, reason: first.unwrap_or_default() });
    }
    Ok(if read.saturating_add(cut) > 0 { LinesHeld::ReadWithoutText } else { LinesHeld::Nothing })
}

fn within_place(wished: &Wished<'_>, place: Option<Range>, pointer: &str) -> Option<Result<Range, Refusal>> {
    let Range { first, last } = place?;
    let asked = Range { first: wished.first.max(first), last: wished.last.min(last) };
    if asked.first > asked.last {
        return Some(Err(Refusal::Past { pointer: pointer.to_owned(), held: LinesHeld::Within { first, last } }));
    }
    Some(Ok(asked))
}

fn line_range(wished: &Wished<'_>, lines: u32, pointer: &str) -> Result<Range, Refusal> {
    let end = wished.last.min(lines);
    if wished.first > end {
        return Err(Refusal::Past { pointer: pointer.to_owned(), held: LinesHeld::UpTo(lines) });
    }
    Ok(Range { first: wished.first, last: end })
}

fn numbering(first: u32, lines: Vec<String>, marks: &[Mark]) -> Vec<Quote> {
    let marked = line_marks(marks, first, lines.len());
    (first..)
        .zip(lines)
        .zip(marked)
        .map(|((number, text), marked)| Quote { number, held: text.len(), text, marked })
        .collect()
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
    matching.map(|line| Quote { text: format!("{}: {}", line.number, line.text), ..*line }).collect()
}

fn framed(here: &Located<'_>, shown: &[LineShown], kept: usize) -> Lines {
    let next = shown.get(kept);
    let last = shown.get(kept.saturating_sub(1)).filter(|_| next.is_some());
    Lines {
        at: here.at(here.first, last.map_or(here.last, |last| last.number)),
        text: String::new(),
        rest: next.map(|next| here.at(next.number, here.last)),
        note: None,
        fields: Vec::new(),
        version: here.version,
    }
}

fn fitting(here: &Located<'_>, shown: &[LineShown], room: usize) -> usize {
    let all = total(shown.iter().map(|line| line.text.len().saturating_add(1))).saturating_sub(1);
    if total([framed(here, shown, shown.len()).cost(), all]) <= room {
        return shown.len();
    }
    let mut before = 0_usize;
    let mut kept = 0_usize;
    for line in shown {
        let more = kept.saturating_add(1);
        if total([framed(here, shown, more).cost(), before, line.text.len()]) > room {
            break;
        }
        before = total([before, line.text.len(), 1]);
        kept = more;
    }
    kept.max(1)
}

fn filled(here: &Located<'_>, entries: Vec<Quote>, wanted: Excerpt<'_>, held: Vec<FieldValue>) -> Lines {
    let shown = shown_by_line(entries);
    let fields = chosen(held, wanted.fields);
    let room = wanted.size.saturating_sub(fields_cost(&fields));
    let kept = fitting(here, &shown, room);
    let mut lines = framed(here, &shown, kept);
    lines.text = shown.iter().take(kept).map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n");
    let least = wanted.size.min(LEAST_SHOWN);
    if let Some(first) = shown.first().filter(|_| lines.cost() > room && lines.text.len() > least) {
        let of = if *wanted.shape == View::Outline { CutText::Outline } else { CutText::Line };
        lines.note = Some(CutLine { number: first.number, held: first.held, of }.to_string());
        let beside = lines.cost().saturating_sub(lines.text.len());
        lines.text.truncate(lines.text.floor_char_boundary(room.saturating_sub(beside).max(least)));
    }
    Lines { fields, ..lines }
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
    let ranged = rest.rsplit_once(':').and_then(|(path, lines)| Some((path, range(lines)?)));
    let (path, range) = ranged.unwrap_or((rest, Range { first: 1, last: u32::MAX }));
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
