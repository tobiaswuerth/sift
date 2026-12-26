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

pub struct Credit {
    pub place: String,
    pub hash: String,
}

impl From<Change> for Credit {
    fn from(change: Change) -> Self {
        Self { place: change.place(), hash: change.hash }
    }
}

fn listed(text: &str) -> Vec<Credit> {
    let pairs = text.split('\0').filter_map(|line| line.split_once(' '));
    pairs.map(|(hash, place)| Credit { place: place.to_owned(), hash: hash.to_owned() }).collect()
}

pub fn credited(folder: &GuardFolder) -> io::Result<BTreeMap<String, String>> {
    let text = there(fs::read_to_string(folder.file(REVIEWED)))?.unwrap_or_default();
    Ok(listed(&text).into_iter().map(|credit| (credit.place, credit.hash)).collect())
}

pub fn credit(folder: &GuardFolder, more: Vec<Credit>) -> io::Result<()> {
    if more.is_empty() {
        return Ok(());
    }
    let mut kept = listed(&there(fs::read_to_string(folder.file(REVIEWED)))?.unwrap_or_default());
    kept.retain(|held| !more.iter().any(|credit| credit.place == held.place));
    kept.extend(more);
    let newest = kept.iter().skip(kept.len().saturating_sub(MOST_REVIEWED));
    let lines: Vec<String> = newest.map(|Credit { place, hash }| format!("{hash} {place}\0")).collect();
    replace(&folder.file(REVIEWED), lines.concat().as_bytes())
}

pub fn credit_file(root: &Path, file: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = GuardFolder::of(root)?;
    if !folder.stands() {
        return Ok(());
    }
    let own = Credit { place: place_of(file), hash: hashed(bytes) };
    folder.alone(&Wall, || credit(&folder, vec![own]))
}
