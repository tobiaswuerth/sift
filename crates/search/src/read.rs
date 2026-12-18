use sift_core::num::{at, thin};
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_core::words::{folded, forms};
use sift_index::snapshot::Snapshot;
use sift_index::texts::Texts;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::{Lines, Refusal, Scope};

/// What a read returns of the lines a pointer names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// The lines themselves.
    #[default]
    Lines,
    /// The headings among them, each with the lines its section spans.
    Outline,
    /// Only the lines that hold this text, case and accents ignored, each with its number.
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

pub fn read(
    scopes: &[Scope],
    pointer: &str,
    (shape, size): (&Shape, usize),
    deadline: Deadline,
) -> Result<Lines, Refusal> {
    let (name, path, first, last) = pointed(pointer).ok_or_else(|| Refusal::Pointer(pointer.to_owned()))?;
    let unknown = || Refusal::Unknown(format!("{name}/{path}"));
    let scope = scopes.iter().find(|scope| scope.name == name).ok_or_else(unknown)?;
    let snapshot = scope.collection.snapshot();
    let entry = held(&snapshot, scope.collection.io(deadline), path)?;
    let path = entry.as_ref().map_or(path, |entry| entry.path.as_str());
    if let Some(State::Failed { reason, .. }) = entry.as_ref().map(|entry| &entry.state) {
        return Err(Refusal::Unread(format!("{name}/{path}"), reason.clone()));
    }
    let content = entry.as_ref().and_then(|entry| entry.state.content());
    let placed = content.and_then(|content| snapshot.place(content));
    let located = placed.and_then(|(part, number)| Some((snapshot.parts().get(at(part))?, number)));
    let (part, number) = located.ok_or_else(unknown)?;
    let texts = &part.opened.texts;
    let last = last.min(texts.length(number));
    if first > last {
        return Err(Refusal::Pointer(pointer.to_owned()));
    }
    let here = Located { name, path, first, last };
    let numbered = |first, last| texts.lines(scope.collection.io(deadline), number, first, last);
    let entries: Vec<(u32, String)> = match shape {
        // Each line kept costs at least one character, so lines past `size` and one more are never needed.
        Shape::Lines => {
            (first..).zip(numbered(first, last.min(first.saturating_add(thin(size).saturating_add(1))))?).collect()
        }
        Shape::Outline => outline(texts, number, (first, last)),
        Shape::Find(text) => {
            let wanted = folded(text.trim());
            if wanted.is_empty() {
                return Err(Refusal::Request("`find` holds no text: give the text to find".to_owned()));
            }
            let lines = (first..).zip(numbered(first, last)?);
            lines
                .filter(|(_, line)| folded(line).contains(&wanted))
                .map(|(at, line)| (at, format!("{at}: {line}")))
                .collect()
        }
    };
    Ok(filled(&here, entries, size))
}

/// The headings of a content between two lines, each as `first-last ## title`, its section ending before the next
/// heading of its level or above.
fn outline(texts: &Texts, number: u32, (first, last): (u32, u32)) -> Vec<(u32, String)> {
    let headings: Vec<(u8, u32, &str)> = texts
        .marks(number)
        .iter()
        .filter_map(|mark| match mark.block.kind {
            Kind::Heading(level) => Some((level, mark.block.first_line, mark.title.as_str())),
            _ => None,
        })
        .collect();
    let end = texts.length(number);
    let mut entries = Vec::new();
    for (place, (level, start, title)) in headings.iter().enumerate() {
        if *start < first || *start > last {
            continue;
        }
        let next = headings.iter().skip(place + 1).find(|(other, _, _)| other <= level);
        let until = next.map_or(end, |(_, line, _)| line.saturating_sub(1));
        entries.push((*start, format!("{start}-{until} {} {title}", "#".repeat(usize::from(*level)))));
    }
    entries
}

/// The entries that fit `size`, whole, the first always; what is left becomes a pointer to the lines not covered.
fn filled(here: &Located<'_>, entries: Vec<(u32, String)>, size: usize) -> Lines {
    let mut taken = 0_usize;
    let mut kept = Vec::new();
    let mut rest = None;
    for (line, text) in entries {
        if !kept.is_empty() && taken + text.len() >= size {
            rest = Some(here.at(line, here.last));
            break;
        }
        taken += text.len() + 1;
        kept.push((line, text));
    }
    let end = rest.as_ref().map_or(here.last, |_| kept.last().map_or(here.first, |(line, _)| *line));
    let text: Vec<String> = kept.into_iter().map(|(_, text)| text).collect();
    Lines { at: here.at(here.first, end), text: text.join("\n"), rest }
}

/// The row of a path as given, else as written in its composed or decomposed form: names of files come in either,
/// and callers type the composed one.
fn held(snapshot: &Snapshot, io: Io<'_>, path: &str) -> Result<Option<Entry>, Failure> {
    for form in std::iter::once(path.to_owned()).chain(forms(path)) {
        if let Some(entry) = snapshot.catalog().get(io, &form)? {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

fn pointed(pointer: &str) -> Option<(&str, &str, u32, u32)> {
    let (name, rest) = pointer.split_once('/')?;
    let ranged = rest.rsplit_once(':').and_then(|(path, lines)| {
        let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
        Some((path, first.parse::<u32>().ok()?, last.parse::<u32>().ok()?))
    });
    let (path, first, last) = ranged.unwrap_or((rest, 1, u32::MAX));
    (!name.is_empty() && first >= 1 && first <= last).then_some((name, path, first, last))
}
