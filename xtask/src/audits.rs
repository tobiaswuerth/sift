use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use toml::Table;

use crate::census::{Dependency, Origin};

pub const UNHELD_AUDIT: &str = "is of a crate that the lockfile holds no more: remove the audit";
const WEEK: u64 = 7;
const DATED: &str = "Published ";
const DELTA: &str = "-> ";
const SENTENCE_WORDS: usize = 6;

pub const MISSING_PUBLISH_DATE: &str = "names no publish date: start its notes with Published YYYY-MM-DD.";
pub const NO_SENTENCE: &str =
    "has no note of a whole sentence, six words or more and a full stop: say what was read, or why nothing was";
pub const UNNAMED_DATE: &str = "has no publish date in the copy of the registry's index that cargo keeps: run `cargo fetch --locked`, or, if the toolchain keeps the index in another form now, mend xtask/src/audits.rs";

pub struct Reviewed {
    pub name: String,
    pub version: String,
    pub notes: String,
}

pub fn read(text: &str, kind: &str) -> io::Result<Vec<Reviewed>> {
    let parsed: Table = text.parse().map_err(io::Error::other)?;
    let mut found = Vec::new();
    for (name, held) in parsed.get(kind).and_then(toml::Value::as_table).into_iter().flatten() {
        for entry in held.as_array().into_iter().flatten() {
            let said = |key: &str| entry.get(key).and_then(toml::Value::as_str);
            found.push(Reviewed {
                name: name.clone(),
                version: said("version").or_else(|| said("delta")).unwrap_or_default().to_owned(),
                notes: said("notes").unwrap_or_default().to_owned(),
            });
        }
    }
    Ok(found)
}

#[must_use]
pub fn sentence(notes: &str) -> bool {
    notes.trim_end().ends_with('.') && notes.split_whitespace().count() >= SENTENCE_WORDS
}

fn leap(year: u64) -> bool {
    year.checked_rem(4) == Some(0) && (year.checked_rem(100) != Some(0) || year.checked_rem(400) == Some(0))
}

fn month_length(year: u64, month: u64) -> Option<u64> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if leap(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn day_number(date: &str) -> Option<u64> {
    let mut parts = date.split('-');
    let year: u64 = parts.next()?.parse().ok()?;
    let month: u64 = parts.next()?.parse().ok()?;
    let day: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || year < 1970 || day == 0 {
        return None;
    }
    let mut days = 0_u64;
    for each in 1970..year {
        days = days.checked_add(if leap(each) { 366 } else { 365 })?;
    }
    let length = month_length(year, month)?;
    if day > length {
        return None;
    }
    for each in 1..month {
        days = days.checked_add(month_length(year, each)?)?;
    }
    days.checked_add(day.checked_sub(1)?)
}

fn too_young(day: u64, today: u64) -> bool {
    today.checked_sub(day).is_none_or(|age| age < WEEK)
}

fn shelf(name: &str) -> PathBuf {
    let letters = |from: usize, many: usize| -> String { name.chars().skip(from).take(many).collect() };
    match name.len() {
        length @ (1 | 2) => PathBuf::from(length.to_string()),
        3 => Path::new("3").join(letters(0, 1)),
        _ => Path::new(&letters(0, 2)).join(letters(2, 2)),
    }
}

fn index(source: &Path) -> Option<PathBuf> {
    let registry = source.parent()?.parent()?;
    Some(registry.join("index").join(source.file_name()?).join(".cache"))
}

struct Release {
    date: String,
    day: u64,
}

fn released(dependency: &Dependency, version: &str) -> Option<Release> {
    let name = dependency.name.to_lowercase();
    let held = fs::read(index(dependency.folder.parent()?)?.join(shelf(&name)).join(name)).ok()?;
    let mut parts = held.split(|byte| *byte == 0);
    parts.find(|part| *part == version.as_bytes())?;
    let entry: Value = serde_json::from_slice(parts.next()?).ok()?;
    let date = entry.get("pubtime")?.as_str()?.split('T').next()?;
    Some(Release { date: date.to_owned(), day: day_number(date)? })
}

#[must_use]
pub fn aged(dependencies: &[Dependency], today: u64) -> Vec<String> {
    let mut found = Vec::new();
    for dependency in dependencies.iter().filter(|dependency| dependency.origin == Origin::Registry) {
        let Dependency { name, version, .. } = dependency;
        match released(dependency, version) {
            None => found.push(format!("{name} {version} {UNNAMED_DATE}")),
            Some(Release { date, day }) if too_young(day, today) => found.push(format!(
                "{name} {version} was published on {date}, less than {WEEK} days ago: wait, or pick an older release"
            )),
            Some(_) => {}
        }
    }
    found
}

fn typed(notes: &str) -> Option<&str> {
    notes.strip_prefix(DATED)?.split_once('.').map(|(date, _)| date)
}

fn misdated(audit: &Reviewed, dependencies: &[Dependency], today: u64) -> Option<String> {
    let name = &audit.name;
    let Some(date) = typed(&audit.notes) else { return Some(format!("audits.{name} {MISSING_PUBLISH_DATE}")) };
    let Some(day) = day_number(date) else {
        return Some(format!("audits.{name} names an unreadable publish date `{date}`: use YYYY-MM-DD"));
    };
    if too_young(day, today) {
        return Some(format!(
            "audits.{name} names publish date {date}, younger than {WEEK} days at this commit: wait or pick an older release"
        ));
    }
    let version = audit.version.split_once(DELTA).map_or(audit.version.as_str(), |(_, reached)| reached);
    let mut known = dependencies.iter().filter(|dependency| dependency.origin == Origin::Registry);
    let told = released(known.find(|dependency| dependency.name == *name)?, version)?.date;
    (told != date).then(|| {
        format!("audits.{name} names publish date {date}, and the registry says {told} of {version}: mend the note")
    })
}

#[must_use]
pub fn departed(audited: &[Reviewed], dependencies: &[Dependency]) -> Vec<String> {
    let held = |audit: &&Reviewed| dependencies.iter().any(|dependency| dependency.name == audit.name);
    let gone = audited.iter().filter(|audit| !held(audit));
    gone.map(|audit| format!("audits.{} {} {UNHELD_AUDIT}", audit.name, audit.version)).collect()
}

#[must_use]
pub fn dated(audited: &[Reviewed], dependencies: &[Dependency], today: u64) -> Vec<String> {
    audited.iter().filter_map(|audit| misdated(audit, dependencies, today)).collect()
}

#[must_use]
pub fn sentences(audited: &[Reviewed]) -> Vec<String> {
    let dated =
        |notes: &str| notes.strip_prefix(DATED).and_then(|rest| rest.split_once(' ')).map(|(_, rest)| rest.to_owned());
    let silent = audited.iter().filter(|entry| !dated(&entry.notes).is_some_and(|rest| sentence(&rest)));
    silent.map(|entry| format!("audits.{} {} {NO_SENTENCE}", entry.name, entry.version)).collect()
}
