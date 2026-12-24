use std::collections::{BTreeMap, BTreeSet, HashMap};

use sift_core::fields::normalised;
use sift_core::words::folded;
use sift_index::snapshot::Part;
use sift_index::terms::Term;
use sift_index::words::Survey;
use sift_store::failure::Failure;
use sift_store::files::Io;

const MOST_TALLIED_DEAD: u32 = 1_024;

pub(crate) fn word_lives(io: Io<'_>, part: &Part, term: &Term) -> Result<bool, Failure> {
    if term.held > part.dead.count() {
        return Ok(true);
    }
    Ok(part.opened.words.listed(io, term)?.live(io, &part.dead, &Survey::default())? > 0)
}

pub(crate) fn field_lives(io: Io<'_>, part: &Part, name: &str) -> Result<bool, Failure> {
    let columns = part.opened.rows.columns();
    let Some(summary) = columns.summary(name) else { return Ok(false) };
    if summary.held > part.dead.count() {
        return Ok(true);
    }
    let present = columns.present(io, name)?;
    Ok(present.is_some_and(|rows| (0..rows.rows()).any(|row| rows.contains(row) && !part.dead.contains(row))))
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct FieldHeld {
    name: String,
    value: Option<String>,
}

pub(crate) enum Removed {
    Tallied(HashMap<FieldHeld, u64>),
    Untallied,
}

impl Removed {
    pub(crate) fn from(io: Io<'_>, part: &Part) -> Result<Self, Failure> {
        let dead = part.dead.count();
        if dead > MOST_TALLIED_DEAD {
            return Ok(Self::Untallied);
        }
        let contents = if dead > 0 { dead_contents(io, part)? } else { BTreeMap::new() };
        let mut tally: HashMap<FieldHeld, u64> = HashMap::new();
        for (content, rows) in contents {
            for held in document_fields(io, part, content)? {
                let lost = tally.entry(held).or_default();
                *lost = lost.saturating_add(rows);
            }
        }
        Ok(Self::Tallied(tally))
    }

    pub(crate) const fn tallied(&self) -> bool {
        matches!(self, Self::Tallied(_))
    }

    pub(crate) fn passages(&self, name: &str, value: Option<&str>) -> u64 {
        match self {
            Self::Tallied(tally) => {
                let held = FieldHeld { name: name.to_owned(), value: value.map(str::to_owned) };
                tally.get(&held).copied().unwrap_or(0)
            }
            Self::Untallied => 0,
        }
    }
}

fn dead_contents(io: Io<'_>, part: &Part) -> Result<BTreeMap<u32, u64>, Failure> {
    let mut contents: BTreeMap<u32, u64> = BTreeMap::new();
    for row in (0..part.dead.rows()).filter(|row| part.dead.contains(*row)) {
        let Some(span) = part.opened.rows.span(io, row)? else { continue };
        let rows = contents.entry(span.content).or_default();
        *rows = rows.saturating_add(1);
    }
    Ok(contents)
}

fn document_fields(io: Io<'_>, part: &Part, content: u32) -> Result<BTreeSet<FieldHeld>, Failure> {
    let texts = &part.opened.texts;
    let mut held = BTreeSet::new();
    let Some(content) = texts.content(io, content)? else { return Ok(held) };
    for field in texts.fields(io, &content)? {
        let name = folded(field.name.trim());
        held.insert(FieldHeld { name: name.clone(), value: None });
        held.insert(FieldHeld { name, value: Some(normalised(&field.value)) });
    }
    Ok(held)
}
