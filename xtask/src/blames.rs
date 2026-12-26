use std::collections::BTreeSet;
use std::fs;
use std::io;

use crate::credits::{Credit, Excuses, credit};
use crate::files::{REPLACING, entries, replace};
use crate::guard_folder::GuardFolder;
use crate::seal::{hashed, hashed_whole};
use crate::turns::Clock;

pub const HELD: &str = "held";
pub const FAULTS: &str = "faults";
pub const MOST_FAULTS: usize = 200;
pub const LEFT_UNKNOWN: &str = "ran a call after which the guard could not look at the gate's files, so nobody knows whether \
                          it changed one: check them with `cargo xtask gate sealed`";
const MISSED_CALLS: &str = "unlooked";
const NAMED_FILES: usize = 8;
const TOLD_AT_ONCE: usize = 8;
const NEW_FAULT: &str = "new ";
const TOLD_FAULT: &str = "told ";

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

fn append(folder: &GuardFolder, more: &[String]) -> io::Result<()> {
    let before = folder.text(FAULTS)?.unwrap_or_default();
    let kept: Vec<String> = before.lines().map(str::to_owned).chain(more.iter().cloned()).collect();
    let older = kept.len().saturating_sub(MOST_FAULTS);
    put(folder, FAULTS, &lined(kept.into_iter().skip(older)))
}

fn gather(folder: &GuardFolder) -> io::Result<()> {
    let names = unlooked(folder)?;
    let mut found = Vec::new();
    for name in &names {
        found.extend(folder.text(name)?.unwrap_or_default().lines().map(str::to_owned));
    }
    if !found.is_empty() {
        append(folder, &found)?;
    }
    names.iter().try_for_each(|name| fs::remove_file(folder.file(name)))
}

pub fn blame(folder: &GuardFolder, clock: &dyn Clock, blame: &Blame<'_>) -> io::Result<()> {
    let (name, agent, files) = (hold(blame.agent), plain(blame.agent), named(blame.places));
    let fault = format!("{NEW_FAULT}{agent} changed {files}; to let it go on, delete \"{}\"", folder.place(&name));
    folder.alone(clock, || {
        let all: BTreeSet<String> =
            held(folder, blame.agent)?.into_iter().flatten().chain(blame.places.to_vec()).collect();
        put(folder, &name, &lined(all.into_iter()))?;
        append(folder, &[fault])
    })
}

fn untold(folder: &GuardFolder) -> io::Result<Option<String>> {
    let text = folder.text(FAULTS)?;
    Ok(text.filter(|text| text.lines().any(|line| line.starts_with(NEW_FAULT))))
}

pub fn news(folder: &GuardFolder, clock: &dyn Clock) -> io::Result<Vec<String>> {
    if untold(folder)?.is_none() && unlooked(folder)?.is_empty() {
        return Ok(Vec::new());
    }
    folder.alone(clock, || {
        gather(folder)?;
        let Some(text) = untold(folder)? else { return Ok(Vec::new()) };
        let mut told = Vec::new();
        let mut kept = String::new();
        for line in text.lines() {
            let fresh = line.strip_prefix(NEW_FAULT).filter(|_| told.len() < TOLD_AT_ONCE);
            told.extend(fresh.map(str::to_owned));
            kept.push_str(&fresh.map_or_else(|| format!("{line}\n"), |fault| format!("{TOLD_FAULT}{fault}\n")));
        }
        put(folder, FAULTS, &kept)?;
        Ok(told)
    })
}
