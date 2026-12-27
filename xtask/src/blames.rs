use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fs;
use std::io;

use crate::credits::{Credit, Excuses, credit};
use crate::files::{REPLACING, entries, replace};
use crate::guard_folder::GuardFolder;
use crate::seal::{hashed, hashed_whole};
use crate::states::there;
use crate::turns::Clock;

pub const HELD: &str = "held";
pub const FAULTS: &str = "faults";
pub const MOST_FAULTS: usize = 200;
pub const LEFT_UNKNOWN: &str = "ran a call after which the guard could not look at the gate's files, so nobody knows whether \
                          it changed one: check them with `cargo xtask gate sealed`";
pub const JOINED: &str = "more faults of sub-agents were noted than the guard keeps, so these are told by their number \
                          alone: check the gate's files with `cargo xtask gate sealed`";
pub const STUCK: &str = "the guard told what this record of its own holds and cannot remove it: close the program that \
                         has it open";
pub const UNWRITABLE: &str = "the guard cannot write this record of its own, so what it holds may be told again: make it \
                              writable, or close the program that has it open";
pub const MOST_TAKEN: usize = 50;
const MISSED_CALLS: &str = "unlooked";
const NAMED_FILES: usize = 8;
const TOLD_AT_ONCE: usize = 8;
const NEW_FAULT: &str = "new ";
const TOLD_FAULT: &str = "told ";
const TAKEN: &str = "taken ";

pub struct Blame<'a> {
    pub agent: &'a str,
    pub places: &'a [String],
}

pub struct Unseen<'a> {
    pub agent: &'a str,
    pub id: &'a str,
    pub why: &'a str,
}

fn hold(agent: &str) -> String {
    format!("{HELD}/{}", hashed_whole(agent.as_bytes()))
}

#[must_use]
pub fn named(places: &[String]) -> String {
    let shown = places.iter().take(NAMED_FILES).map(String::as_str).collect::<Vec<_>>().join(", ");
    let more = places.len().saturating_sub(NAMED_FILES);
    if more == 0 { shown } else { format!("{shown} and {more} more") }
}

fn put(folder: &GuardFolder, name: &str, text: &str) -> io::Result<()> {
    let own = Credit { place: folder.place(name), hash: hashed(text.as_bytes()), excuses: Excuses::Everybody };
    credit(folder, vec![own])?;
    replace(&folder.file(name), text.as_bytes())
}

pub fn held(folder: &GuardFolder, agent: &str) -> io::Result<Option<Vec<String>>> {
    let text = folder.text(&hold(agent))?;
    Ok(text.map(|text| text.lines().map(str::to_owned).collect()))
}

fn lined(lines: impl Iterator<Item = String>) -> String {
    lines.map(|line| line + "\n").collect()
}

fn plain(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_control()).collect()
}

pub fn unseen(folder: &GuardFolder, call: &Unseen<'_>) -> io::Result<()> {
    let name = hashed_whole(format!("{}\0{}", call.agent, call.id).as_bytes());
    let fault = plain(&format!("{NEW_FAULT}{} {LEFT_UNKNOWN}: {}", call.agent, call.why));
    replace(&folder.file(MISSED_CALLS).join(name), format!("{fault}\n").as_bytes())
}

fn unlooked(folder: &GuardFolder) -> io::Result<Vec<String>> {
    let listed = entries(&folder.file(MISSED_CALLS))?;
    let names = listed.iter().map(|entry| format!("{MISSED_CALLS}/{}", entry.file_name().to_string_lossy()));
    Ok(names.filter(|name| !name.ends_with(REPLACING)).collect())
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Weight {
    Number,
    Look,
    Change,
}

fn joined(line: &str) -> Option<usize> {
    line.strip_prefix(NEW_FAULT)?.strip_suffix(JOINED)?.trim_end().parse().ok()
}

fn weight(line: &str) -> Weight {
    match joined(line) {
        Some(_) => Weight::Number,
        None if line.contains(LEFT_UNKNOWN) => Weight::Look,
        None => Weight::Change,
    }
}

fn shortened(mut fresh: Vec<String>) -> Vec<String> {
    fresh.sort_by_key(|line| weight(line));
    let mut kept = fresh.split_off(fresh.len().saturating_sub(MOST_FAULTS.saturating_sub(1)));
    let number = fresh.iter().map(|line| joined(line).unwrap_or(1)).fold(0, usize::saturating_add);
    kept.sort_by_key(|line| Reverse(weight(line)));
    kept.push(format!("{NEW_FAULT}{number} {JOINED}"));
    kept
}

fn fitted(lines: Vec<String>) -> Vec<String> {
    if lines.len() <= MOST_FAULTS {
        return lines;
    }
    let (fresh, mut told): (Vec<String>, Vec<String>) = lines.into_iter().partition(|line| line.starts_with(NEW_FAULT));
    let fresh = if fresh.len() > MOST_FAULTS { shortened(fresh) } else { fresh };
    let room = MOST_FAULTS.saturating_sub(fresh.len());
    let newest = told.split_off(told.len().saturating_sub(room));
    newest.into_iter().chain(fresh).collect()
}

struct Kept {
    lines: Vec<String>,
    taken: Vec<String>,
}

fn kept(text: &str) -> Kept {
    let (taken, lines): (Vec<&str>, Vec<&str>) = text.lines().partition(|line| line.starts_with(TAKEN));
    let names = taken.iter().filter_map(|line| line.strip_prefix(TAKEN)).map(str::to_owned).collect();
    Kept { lines: lines.into_iter().map(str::to_owned).collect(), taken: names }
}

impl Kept {
    fn text(&self) -> String {
        let taken = self.taken.iter().map(|name| format!("{TAKEN}{name}"));
        lined(self.lines.iter().cloned().chain(taken))
    }
}

fn change(folder: &GuardFolder, before: &str, kept: &Kept) -> io::Result<()> {
    let text = kept.text();
    if text == before { Ok(()) } else { put(folder, FAULTS, &text) }
}

fn append(folder: &GuardFolder, fault: &str) -> io::Result<()> {
    let Kept { mut lines, taken } = kept(&folder.text(FAULTS)?.unwrap_or_default());
    lines.push(fault.to_owned());
    put(folder, FAULTS, &Kept { lines: fitted(lines), taken }.text())
}

struct News {
    told: Vec<String>,
    damaged: Vec<String>,
}

struct Records {
    names: Vec<String>,
    lines: Vec<String>,
}

fn records(folder: &GuardFolder, names: Vec<String>, most: usize, damaged: &mut Vec<String>) -> Records {
    let mut found = Records { names: Vec::new(), lines: Vec::new() };
    for name in names {
        if found.names.len() == most {
            break;
        }
        match folder.text(&name) {
            Ok(text) => {
                found.lines.extend(text.unwrap_or_default().lines().map(str::to_owned));
                found.names.push(name);
            }
            Err(error) => damaged.push(error.to_string()),
        }
    }
    found
}

fn stuck(folder: &GuardFolder, names: Vec<String>, damaged: &mut Vec<String>) -> Vec<String> {
    let mut left = Vec::new();
    for name in names {
        if let Err(error) = there(fs::remove_file(folder.file(&name))) {
            damaged.push(format!("{}: {STUCK}: {error}", folder.place(&name)));
            left.push(name);
        }
    }
    left
}

fn unwritable(folder: &GuardFolder, error: &io::Error) -> String {
    format!("{}: {UNWRITABLE}: {error}", folder.place(FAULTS))
}

fn tell(folder: &GuardFolder, before: &str, names: Vec<String>) -> io::Result<News> {
    let mut damaged = Vec::new();
    let Kept { mut lines, taken } = kept(before);
    let (mut again, fresh): (Vec<String>, Vec<String>) = names.into_iter().partition(|name| taken.contains(name));
    let records = records(folder, fresh, MOST_TAKEN, &mut damaged);
    lines.extend(records.lines);
    let mut lines = fitted(lines);
    let mut told = Vec::new();
    for line in &mut lines {
        if let Some(fault) = line.strip_prefix(NEW_FAULT).filter(|_| told.len() < TOLD_AT_ONCE).map(str::to_owned) {
            *line = format!("{TOLD_FAULT}{fault}");
            told.push(fault);
        }
    }
    again.extend(records.names);
    let noted = Kept { lines, taken: again };
    change(folder, before, &noted)?;
    let between = noted.text();
    let left = Kept { lines: noted.lines, taken: stuck(folder, noted.taken, &mut damaged) };
    damaged.extend(change(folder, &between, &left).err().map(|error| unwritable(folder, &error)));
    Ok(News { told, damaged })
}

fn straight(folder: &GuardFolder, before: &str, names: Vec<String>) -> News {
    let mut damaged = Vec::new();
    let Kept { lines, taken } = kept(before);
    let fresh = names.into_iter().filter(|name| !taken.contains(name)).collect();
    let records = records(folder, fresh, TOLD_AT_ONCE, &mut damaged);
    let _left = stuck(folder, records.names, &mut damaged);
    let faults = records.lines.iter().chain(&lines).filter_map(|line| line.strip_prefix(NEW_FAULT));
    News { told: faults.take(TOLD_AT_ONCE).map(str::to_owned).collect(), damaged }
}

fn wait(folder: &GuardFolder, fault: &str) -> io::Result<()> {
    replace(&folder.file(MISSED_CALLS).join(hashed_whole(fault.as_bytes())), format!("{fault}\n").as_bytes())
}

pub fn blame(folder: &GuardFolder, clock: &dyn Clock, blame: &Blame<'_>) -> io::Result<()> {
    let (name, agent, files) = (hold(blame.agent), plain(blame.agent), named(blame.places));
    let fault = format!("{NEW_FAULT}{agent} changed {files}; to let it go on, delete \"{}\"", folder.place(&name));
    folder.alone(clock, || {
        let all: BTreeSet<String> =
            held(folder, blame.agent)?.into_iter().flatten().chain(blame.places.to_vec()).collect();
        put(folder, &name, &lined(all.into_iter()))?;
        append(folder, &fault).or_else(|unwritten| {
            wait(folder, &fault).map_err(|error| io::Error::other(format!("{unwritten}, and {error}")))
        })
    })
}

fn untold(folder: &GuardFolder) -> io::Result<Option<String>> {
    let text = folder.text(FAULTS)?;
    Ok(text.filter(|text| text.lines().any(|line| line.starts_with(NEW_FAULT))))
}

fn all_news(folder: &GuardFolder) -> News {
    let mut unlisted = Vec::new();
    let names = unlooked(folder).unwrap_or_else(|error| {
        unlisted.push(folder.unusable(MISSED_CALLS, &error).to_string());
        Vec::new()
    });
    let mut news = match folder.text(FAULTS) {
        Ok(before) => {
            let before = before.unwrap_or_default();
            tell(folder, &before, names.clone()).unwrap_or_else(|error| {
                unlisted.push(unwritable(folder, &error));
                straight(folder, &before, names)
            })
        }
        Err(error) => {
            unlisted.push(error.to_string());
            straight(folder, "", names)
        }
    };
    news.damaged.extend(unlisted);
    news.damaged.truncate(TOLD_AT_ONCE);
    news
}

pub fn news(folder: &GuardFolder, clock: &dyn Clock) -> io::Result<Vec<String>> {
    let nothing = matches!(untold(folder), Ok(None)) && matches!(unlooked(folder), Ok(names) if names.is_empty());
    if nothing {
        return Ok(Vec::new());
    }
    folder.alone(clock, || {
        let News { told, damaged } = all_news(folder);
        Ok([told, damaged].concat())
    })
}
