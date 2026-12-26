use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use crate::credits::credit_file;
use crate::files::{own_folder, present, replace};
use crate::seal::fingerprint;

pub const STAMP: &str = "sift-stamp";
pub const UNSEEN: &str = "what is staged, or the list of private words";

pub struct Sight {
    print: String,
    written: BTreeMap<String, SystemTime>,
}

impl Sight {
    pub fn taken(root: &Path, judge: &str) -> io::Result<Self> {
        let print = print(root, judge)?;
        let mut written = BTreeMap::new();
        for path in present(root)?.into_iter().filter(|path| root.join(path).is_file()) {
            let at = fs::metadata(root.join(&path))?.modified()?;
            written.insert(path, at);
        }
        Ok(Self { print, written })
    }

    #[must_use]
    pub fn since(&self, before: &Self) -> Vec<String> {
        let all: BTreeSet<&String> = self.written.keys().chain(before.written.keys()).collect();
        let changed = all.into_iter().filter(|path| self.written.get(*path) != before.written.get(*path));
        let named: Vec<String> = changed.cloned().collect();
        let unseen = named.is_empty() && self.print != before.print;
        if unseen { vec![UNSEEN.to_owned()] } else { named }
    }
}

pub fn judging(program: &Path) -> io::Result<String> {
    let built = fs::metadata(program)?;
    let at = built.modified()?.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
    Ok(format!("{} {}", built.len(), at.as_nanos()))
}

fn print(root: &Path, judge: &str) -> io::Result<String> {
    Ok(format!("{}\n{judge}\n", fingerprint(root)?))
}

fn place(root: &Path) -> io::Result<PathBuf> {
    Ok(own_folder(root)?.join(STAMP))
}

#[must_use]
pub fn stamped(root: &Path, judge: &str) -> bool {
    let held = place(root).and_then(fs::read_to_string).ok();
    held.is_some() && held == print(root, judge).ok()
}

pub fn stamp(root: &Path, sight: &Sight) -> io::Result<()> {
    let file = place(root)?;
    credit_file(root, &file, sight.print.as_bytes())?;
    replace(&file, sight.print.as_bytes())
}
