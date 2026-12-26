use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use crate::files::replace;
use crate::guard_folder::GuardFolder;
use crate::seal::hashed;
use crate::states::{Change, place_of, there};
use crate::turns::Wall;

pub const REVIEWED: &str = "reviewed";
pub const MOST_REVIEWED: usize = 4096;
const BESIDE: char = '~';

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Excuses {
    Everybody,
    AllButItsAgent,
}

#[derive(PartialEq, Eq)]
pub struct Credit {
    pub place: String,
    pub hash: String,
    pub excuses: Excuses,
}

impl From<Change> for Credit {
    fn from(change: Change) -> Self {
        Self { place: change.place(), hash: change.hash, excuses: Excuses::Everybody }
    }
}

impl Credit {
    #[must_use]
    pub fn of(change: Change, excuses: Excuses) -> Self {
        Self { excuses, ..Self::from(change) }
    }

    fn read(line: &str) -> Option<Self> {
        let (marked, place) = line.split_once(' ')?;
        let beside = marked.strip_suffix(BESIDE);
        let excuses = if beside.is_some() { Excuses::AllButItsAgent } else { Excuses::Everybody };
        Some(Self { place: place.to_owned(), hash: beside.unwrap_or(marked).to_owned(), excuses })
    }

    fn written(&self) -> String {
        let mark = if self.excuses == Excuses::AllButItsAgent { BESIDE.to_string() } else { String::new() };
        format!("{}{mark} {}\0", self.hash, self.place)
    }

    fn covers(&self, other: &Self) -> bool {
        self.excuses == Excuses::Everybody && self.place == other.place && self.hash == other.hash
    }
}

fn listed(text: &str) -> Vec<Credit> {
    text.split('\0').filter_map(Credit::read).collect()
}

pub fn credited(folder: &GuardFolder) -> io::Result<BTreeMap<String, Credit>> {
    let text = there(fs::read_to_string(folder.file(REVIEWED)))?.unwrap_or_default();
    Ok(listed(&text).into_iter().map(|credit| (credit.place.clone(), credit)).collect())
}

pub fn credit(folder: &GuardFolder, mut more: Vec<Credit>) -> io::Result<()> {
    if more.is_empty() {
        return Ok(());
    }
    let mut kept = listed(&there(fs::read_to_string(folder.file(REVIEWED)))?.unwrap_or_default());
    for credit in more.iter_mut().filter(|credit| kept.iter().any(|held| held.covers(credit))) {
        credit.excuses = Excuses::Everybody;
    }
    kept.retain(|held| !more.iter().any(|credit| credit.place == held.place));
    kept.extend(more);
    let newest = kept.iter().skip(kept.len().saturating_sub(MOST_REVIEWED));
    let lines: Vec<String> = newest.map(Credit::written).collect();
    replace(&folder.file(REVIEWED), lines.concat().as_bytes())
}

pub fn credit_file(root: &Path, file: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = GuardFolder::of(root)?;
    if !folder.stands() {
        return Ok(());
    }
    let own = Credit { place: place_of(file), hash: hashed(bytes), excuses: Excuses::Everybody };
    folder.alone(&Wall, || credit(&folder, vec![own]))
}
