use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::files::git;
use crate::machines::names_machine;
use crate::private::{self, LISTED, listed_words, refused};

pub const REWRITE: &str = "rewrite the commit before it is pushed, since what is once public stays so";
const MESSAGE: &str = "its message";
const COMMIT_MARK: char = '\u{1}';
const PATCHES: &[&str] =
    &["--no-color", "--no-ext-diff", "--no-textconv", "--text", "--unified=0", "--diff-merges=remerge", "--patch"];

pub struct Commit {
    pub hash: String,
    pub added: BTreeMap<String, String>,
}

fn log(root: &Path, shown: &[&str]) -> io::Result<String> {
    git(root, &[&["-c", "core.quotePath=false", "log"], shown, &["HEAD", "--not", "--remotes"]].concat())
}

fn patches(logged: &str) -> BTreeMap<&str, Vec<&str>> {
    let mut found: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut commit = "";
    for line in logged.lines() {
        match line.strip_prefix(COMMIT_MARK) {
            Some(hash) => commit = hash,
            None => found.entry(commit).or_default().push(line),
        }
    }
    found
}

#[must_use]
pub fn read(messages: &str, logged: &str) -> Vec<Commit> {
    let patches = patches(logged);
    let commits = messages.split('\0').filter_map(|commit| commit.split_once('\n')).map(|(hash, message)| {
        let patch = patches.get(hash).map_or(&[][..], Vec::as_slice);
        Commit { hash: hash.to_owned(), added: added(message, patch) }
    });
    commits.collect()
}

fn unpublished(root: &Path) -> io::Result<Vec<Commit>> {
    if git(root, &["rev-parse", "--quiet", "--verify", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }
    let messages = log(root, &["-z", "--no-patch", "--format=%h%n%B"])?;
    Ok(read(&messages, &log(root, &[PATCHES, &["--format=%x01%h"]].concat())?))
}

fn added(message: &str, patch: &[&str]) -> BTreeMap<String, String> {
    let mut found = BTreeMap::from([(MESSAGE.to_owned(), message.to_owned())]);
    let mut place = String::new();
    let mut heading = false;
    for line in patch {
        if line.starts_with("diff --git ") {
            heading = true;
        } else if line.starts_with("@@ ") {
            heading = false;
        } else if heading {
            if let Some(path) = line.strip_prefix("+++ ") {
                path.strip_prefix("b/").unwrap_or(path).trim_end_matches('\t').clone_into(&mut place);
            }
        } else if let Some(text) = line.strip_prefix('+') {
            let under = found.entry(place.clone()).or_default();
            under.push_str(text);
            under.push('\n');
        }
    }
    found
}

fn commit_faults(commit: &Commit, words: &[String]) -> Vec<String> {
    let Commit { hash, added } = commit;
    let mut found = Vec::new();
    for (place, text) in added {
        let numbers = refused(place, text, words).into_iter();
        found.extend(
            numbers.map(|number| format!("commit {hash} adds private word {number} {LISTED}, in {place}: {REWRITE}")),
        );
        if names_machine(place, text) {
            found.push(format!("commit {hash} names a folder of a machine in {place}: {REWRITE}"));
        }
    }
    found
}

#[must_use]
pub fn faults(root: &Path, words: &[String]) -> Vec<String> {
    match unpublished(root) {
        Ok(commits) => commits.iter().flat_map(|commit| commit_faults(commit, words)).collect(),
        Err(error) => vec![format!("the commits that are not published cannot be read: {error}")],
    }
}

#[must_use]
pub fn all_faults(root: &Path) -> Vec<String> {
    match listed_words(root) {
        Ok(words) => [private::faults(root), faults(root, &words)].concat(),
        Err(unlisted) => vec![unlisted.to_string()],
    }
}
