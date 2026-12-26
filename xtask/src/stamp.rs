use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

use crate::files::{git, present, replace};
use crate::seal::fingerprint;

const STAMP: &str = "sift-stamp";
pub const UNSEEN: &str = "what is staged, or the list of private words";

pub struct Sight {
    print: String,
    written: BTreeMap<String, SystemTime>,
}

impl Sight {
    pub fn taken(root: &Path) -> io::Result<Self> {
        let print = fingerprint(root)?;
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

fn place(root: &Path) -> io::Result<PathBuf> {
    let own = git(root, &["rev-parse", "--absolute-git-dir"])?;
    Ok(Path::new(own.trim()).join(STAMP))
}

#[must_use]
pub fn stamped(root: &Path) -> bool {
    let held = place(root).and_then(fs::read_to_string).ok();
    held.is_some() && held == fingerprint(root).ok()
}

pub fn stamp(root: &Path, sight: &Sight) -> io::Result<()> {
    replace(&place(root)?, sight.print.as_bytes())
}
