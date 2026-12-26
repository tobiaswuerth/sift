use std::io;
use std::path::Path;

use crate::children;
use crate::commits;
use crate::files::git;
use crate::machines::traced;
use crate::private::{self, LISTED, MACHINE_NAMED, listed_words, made_by};
use crate::stamp;
use crate::waits::{ANSWER, ended, fault};

pub const UNHEARD_PUSH: &str = "what git told the push hook is no list of refs, so nothing of the push was read: push \
                          again, and report it if this stays";
pub const UNBARRED: &str = "holds commits that no remote has, and the bar did not pass on it in this checkout: check \
                            it out, let the tree rest, run `cargo xtask bar`, and push again";
pub const LEAKING: &str = "the commits that are pushed hold a secret: rewrite them before they are pushed, since what \
                           is once public stays so";
const NOTES: &str = "refs/notes/";
const TAG: &str = "tag";
const FIELDS: usize = 4;
const SCAN: &[&str] = &["git", ".", "--no-banner", "--redact", "--ignore-gitleaks-allow"];
const EVERY_COMMIT: &[&str] = &["--full-history", "--text", "--diff-merges=remerge"];
const UNPUBLISHED: &[&str] = &["--not", "--remotes"];

pub struct Pushed {
    pub name: String,
    pub tip: String,
}

#[must_use]
pub fn told(lines: &str) -> Option<Vec<Pushed>> {
    let mut found = Vec::new();
    for line in lines.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (Some(name), Some(tip), FIELDS) = (fields.first(), fields.get(1), fields.len()) else { return None };
        if tip.chars().any(|digit| digit != '0') {
            found.push(Pushed { name: (*name).to_owned(), tip: (*tip).to_owned() });
        }
    }
    Some(found)
}

fn tag_faults(root: &Path, pushed: &Pushed, words: &[String]) -> io::Result<Vec<String>> {
    if git(root, &["cat-file", "-t", &pushed.tip])?.trim() != TAG {
        return Ok(Vec::new());
    }
    let text = git(root, &["cat-file", TAG, &pushed.tip])?;
    let name = &pushed.name;
    let private = made_by(text.as_bytes(), words).into_iter();
    let named = private.map(|number| format!("the tag {name} holds private word {number} {LISTED}"));
    let placed = traced(&text).into_iter().map(|number| format!("line {number} of the tag {name} {MACHINE_NAMED}"));
    Ok(named.chain(placed).collect())
}

fn unbarred(root: &Path, pushed: &[Pushed]) -> io::Result<Vec<String>> {
    let head = git(root, &["rev-parse", "--quiet", "--verify", "HEAD"]).unwrap_or_default();
    let rested = git(root, &["status", "--porcelain"])?.trim().is_empty();
    let passed = rested && stamp::stamped(root);
    let mut found = Vec::new();
    for one in pushed.iter().filter(|one| !one.name.starts_with(NOTES)) {
        let commit = git(root, &["rev-parse", "--verify", &format!("{}^{{commit}}", one.tip)])?;
        let fresh = git(root, &[&["rev-list", "--max-count=1", commit.trim()], UNPUBLISHED].concat())?;
        let barred = passed && commit.trim() == head.trim();
        if !(fresh.trim().is_empty() || barred) {
            found.push(format!("{} {UNBARRED}", one.name));
        }
    }
    Ok(found)
}

fn leaks(root: &Path, tips: &[&str], scanner: &str) -> Vec<String> {
    let range = [EVERY_COMMIT, tips, UNPUBLISHED].concat().join(" ");
    let mut scan = children::program(scanner);
    scan.args(SCAN).arg(format!("--log-opts={range}"));
    match ended(scan.current_dir(root), ANSWER) {
        Ok(status) if status.success() => Vec::new(),
        Ok(_) => vec![LEAKING.to_owned()],
        Err(error) => vec![fault(scanner, &error)],
    }
}

fn unreadable(error: &io::Error) -> Vec<String> {
    vec![format!("what is pushed cannot be read, so it was not checked: {error}")]
}

#[must_use]
pub fn faults(root: &Path, lines: &str, scanner: &str) -> Vec<String> {
    let Some(pushed) = told(lines) else { return vec![UNHEARD_PUSH.to_owned()] };
    if pushed.is_empty() {
        return Vec::new();
    }
    let words = match listed_words(root) {
        Ok(words) => words,
        Err(unlisted) => return vec![unlisted.to_string()],
    };
    let tips: Vec<&str> = pushed.iter().map(|one| one.tip.as_str()).collect();
    let mut found = private::faults(root);
    found.extend(commits::leaving(root, &tips, &words));
    for one in &pushed {
        found.extend(tag_faults(root, one, &words).unwrap_or_else(|error| unreadable(&error)));
    }
    found.extend(unbarred(root, &pushed).unwrap_or_else(|error| unreadable(&error)));
    found.extend(leaks(root, &tips, scanner));
    found
}
