use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::files::{git, git_bytes};
use crate::machines::names_machine;
use crate::private::{self, IDENTITY, LISTED, held, listed_words, made_by, refused};

pub const REWRITE: &str = "rewrite the commit before it is pushed, since what is once public stays so";
const MESSAGE: &str = "its message";
const COMMIT_MARK: u8 = 1;
const NAME_MARK: char = '\u{1}';
const HEAD: &str = "HEAD";
const TOLD: &[&str] = &["-z", "--no-patch", "--format=%h%n%an%n%ae%n%cn%n%ce%n%B"];
const PATCHES: &[&str] = &[
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--text",
    "--unified=0",
    "--diff-merges=remerge",
    "--patch",
    "--format=%x01%h",
];
const NAMES: &[&str] = &["--name-only", "--no-renames", "--diff-merges=remerge", "--format=%x01%h"];
const MAKER_LINES: usize = 4;

pub struct Commit {
    pub hash: String,
    pub makers: String,
    pub named: Vec<String>,
    pub added: BTreeMap<String, Vec<u8>>,
}

pub struct Logs<'a> {
    pub told: &'a str,
    pub patches: &'a [u8],
    pub names: &'a str,
}

fn log(root: &Path, shown: &[&str], tips: &[&str]) -> io::Result<Vec<u8>> {
    git_bytes(root, &[&["-c", "core.quotePath=false", "log"], shown, tips, &["--not", "--remotes"]].concat())
}

fn patches(logged: &[u8]) -> BTreeMap<&[u8], Vec<&[u8]>> {
    let mut found: BTreeMap<&[u8], Vec<&[u8]>> = BTreeMap::new();
    let mut commit: &[u8] = &[];
    for line in logged.split(|byte| *byte == b'\n') {
        match line.strip_prefix(&[COMMIT_MARK]) {
            Some(hash) => commit = hash,
            None => found.entry(commit).or_default().push(line),
        }
    }
    found
}

fn names(listed: &str) -> BTreeMap<&str, Vec<String>> {
    let mut found: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut commit = "";
    for line in listed.lines().filter(|line| !line.is_empty()) {
        match line.strip_prefix(NAME_MARK) {
            Some(hash) => commit = hash,
            None => found.entry(commit).or_default().push(line.to_owned()),
        }
    }
    found
}

#[must_use]
pub fn read(logs: &Logs<'_>) -> Vec<Commit> {
    let (patches, names) = (patches(logs.patches), names(logs.names));
    let commits = logs.told.split('\0').filter_map(|commit| commit.split_once('\n')).map(|(hash, rest)| {
        let mut lines = rest.splitn(MAKER_LINES.saturating_add(1), '\n');
        let makers: Vec<&str> = lines.by_ref().take(MAKER_LINES).collect();
        let message = lines.next().unwrap_or_default();
        let patch = patches.get(hash.as_bytes()).map_or(&[][..], Vec::as_slice);
        Commit {
            hash: hash.to_owned(),
            makers: makers.join("\n"),
            named: names.get(hash).cloned().unwrap_or_default(),
            added: added(message, patch),
        }
    });
    commits.collect()
}

fn unpublished(root: &Path, tips: &[&str]) -> io::Result<Vec<Commit>> {
    if tips == [HEAD] && git(root, &["rev-parse", "--quiet", "--verify", HEAD]).is_err() {
        return Ok(Vec::new());
    }
    let told = String::from_utf8_lossy(&log(root, TOLD, tips)?).into_owned();
    let names = String::from_utf8_lossy(&log(root, NAMES, tips)?).into_owned();
    Ok(read(&Logs { told: &told, patches: &log(root, PATCHES, tips)?, names: &names }))
}

fn added(message: &str, patch: &[&[u8]]) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::from([(MESSAGE.to_owned(), message.as_bytes().to_vec())]);
    let mut place = String::new();
    let mut heading = false;
    for line in patch {
        if line.starts_with(b"diff --git ") {
            heading = true;
        } else if line.starts_with(b"@@ ") {
            heading = false;
        } else if heading {
            if let Some(named) = line.strip_prefix(b"+++ ") {
                let named = String::from_utf8_lossy(named.strip_prefix(b"b/").unwrap_or(named));
                named.trim_end_matches('\t').clone_into(&mut place);
            }
        } else if let Some(text) = line.strip_prefix(b"+") {
            let under = found.entry(place.clone()).or_default();
            under.extend_from_slice(text);
            under.push(b'\n');
        }
    }
    found
}

fn commit_faults(commit: &Commit, words: &[String]) -> Vec<String> {
    let Commit { hash, makers, named, added } = commit;
    let adds = |number: usize, place: &str| {
        format!("commit {hash} adds private word {number} {LISTED}, in {place}: {REWRITE}")
    };
    let mut found: Vec<String> =
        made_by(makers.as_bytes(), words).into_iter().map(|number| adds(number, IDENTITY)).collect();
    for path in named {
        let numbers = held(path.as_bytes(), words).into_iter();
        found.extend(numbers.map(|number| adds(number, &format!("the name of {path}"))));
    }
    for (place, text) in added {
        found.extend(refused(place, text, words).into_iter().map(|number| adds(number, place)));
        if names_machine(place, text) {
            found.push(format!("commit {hash} names a folder of a machine in {place}: {REWRITE}"));
        }
    }
    found
}

#[must_use]
pub fn leaving(root: &Path, tips: &[&str], words: &[String]) -> Vec<String> {
    match unpublished(root, tips) {
        Ok(commits) => commits.iter().flat_map(|commit| commit_faults(commit, words)).collect(),
        Err(error) => vec![format!("the commits that are not published cannot be read: {error}")],
    }
}

#[must_use]
pub fn faults(root: &Path, words: &[String]) -> Vec<String> {
    leaving(root, &[HEAD], words)
}

#[must_use]
pub fn all_faults(root: &Path) -> Vec<String> {
    match listed_words(root) {
        Ok(words) => [private::faults(root), faults(root, &words)].concat(),
        Err(unlisted) => vec![unlisted.to_string()],
    }
}
