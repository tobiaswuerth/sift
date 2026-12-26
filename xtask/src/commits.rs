use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::files::git;
use crate::machines::names_machine;
use crate::private::{self, LISTED, listed_words, refused};

pub const REWRITE: &str = "rewrite the commit before it is pushed, since what is once public stays so";
const MESSAGE: &str = "its message";
const COMMIT_MARK: char = '\u{1}';

fn unpublished(root: &Path) -> io::Result<String> {
    if git(root, &["rev-parse", "--quiet", "--verify", "HEAD"]).is_err() {
        return Ok(String::new());
    }
    let shown = ["--no-color", "--no-ext-diff", "--no-textconv", "--text", "--unified=0", "--patch"];
    let chosen = ["--format=%x01%h%n%B", "HEAD", "--not", "--remotes"];
    git(root, &[["-c", "core.quotePath=false", "log"].as_slice(), &shown, &chosen].concat())
}

#[must_use]
pub fn added(patch: &str) -> BTreeMap<String, String> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let mut place = MESSAGE.to_owned();
    let mut heading = false;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            heading = true;
        } else if line.starts_with("@@ ") {
            heading = false;
        } else if heading {
            if let Some(path) = line.strip_prefix("+++ ") {
                path.strip_prefix("b/").unwrap_or(path).trim_end_matches('\t').clone_into(&mut place);
            }
        } else if place == MESSAGE || line.starts_with('+') {
            let text = found.entry(place.clone()).or_default();
            text.push_str(if place == MESSAGE { line } else { line.get(1..).unwrap_or_default() });
            text.push('\n');
        }
    }
    found
}

fn commit_faults(commit: &str, words: &[String]) -> Vec<String> {
    let (hash, patch) = commit.split_once('\n').unwrap_or((commit, ""));
    let mut found = Vec::new();
    for (place, text) in &added(patch) {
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
        Ok(patches) => patches.split(COMMIT_MARK).skip(1).flat_map(|commit| commit_faults(commit, words)).collect(),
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
