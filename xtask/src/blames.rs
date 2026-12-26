use std::collections::BTreeSet;
use std::fs;
use std::io;

use crate::credits::{Credit, Excuses, credit};
use crate::files::replace;
use crate::guard_folder::GuardFolder;
use crate::seal::{hashed, hashed_whole};
use crate::states::there;
use crate::turns::Clock;

pub const HELD: &str = "held";
pub const FAULTS: &str = "faults";
pub const MOST_FAULTS: usize = 200;
const NAMED_FILES: usize = 8;
const TOLD_AT_ONCE: usize = 8;
const NEW_FAULT: &str = "new ";
const TOLD_FAULT: &str = "told ";

pub struct Blame<'a> {
    pub agent: &'a str,
    pub places: &'a [String],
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
    let text = there(fs::read_to_string(folder.file(&hold(agent))))?;
    Ok(text.map(|text| text.lines().map(str::to_owned).collect()))
}

fn lined(lines: impl Iterator<Item = String>) -> String {
    lines.map(|line| line + "\n").collect()
}

pub fn blame(folder: &GuardFolder, clock: &dyn Clock, blame: &Blame<'_>) -> io::Result<()> {
    let (name, agent) = (hold(blame.agent), blame.agent.chars().filter(|letter| !letter.is_control()));
    let (agent, files) = (agent.collect::<String>(), named(blame.places));
    let fault = format!("{NEW_FAULT}{agent} changed {files}; to let it go on, delete \"{}\"", folder.place(&name));
    folder.alone(clock, || {
        let all: BTreeSet<String> =
            held(folder, blame.agent)?.into_iter().flatten().chain(blame.places.to_vec()).collect();
        put(folder, &name, &lined(all.into_iter()))?;
        let before = there(fs::read_to_string(folder.file(FAULTS)))?.unwrap_or_default();
        let kept: Vec<String> = before.lines().map(str::to_owned).chain([fault]).collect();
        let older = kept.len().saturating_sub(MOST_FAULTS);
        put(folder, FAULTS, &lined(kept.into_iter().skip(older)))
    })
}

fn untold(folder: &GuardFolder) -> io::Result<Option<String>> {
    let text = there(fs::read_to_string(folder.file(FAULTS)))?;
    Ok(text.filter(|text| text.lines().any(|line| line.starts_with(NEW_FAULT))))
}

pub fn news(folder: &GuardFolder, clock: &dyn Clock) -> io::Result<Vec<String>> {
    if untold(folder)?.is_none() {
        return Ok(Vec::new());
    }
    folder.alone(clock, || {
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
