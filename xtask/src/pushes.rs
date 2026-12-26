use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use crate::children;
use crate::commits::{self, Stored, UNPUBLISHED};
use crate::files::{git, git_bytes};
use crate::machines::names_machine;
use crate::private::{self, LISTED, MACHINE_NAMED, held, listed_words, made_by};
use crate::staged;
use crate::stamp;
use crate::waits::{ANSWER, ended, fault};

pub const UNHEARD_PUSH: &str = "what git told the push hook is no list of refs, so nothing of the push was read: push \
                          again, and report it if this stays";
pub const UNBARRED: &str = "holds commits that no remote has, and the bar did not pass on it in this checkout, as it \
                            lies now and by this build of the gate tool: check it out, let the tree rest (what does \
                            not rest, if anything, is named below), run `cargo xtask bar`, and push again";
pub const LEAKING: &str = "the scan for secrets did not pass what is pushed, and says why above: where it found a \
                           secret, rewrite the commit before it is pushed, since what is once public stays so";
pub const DEEP_TAG: &str = "stands behind more tags than are followed, so it was not read: tag the commit itself";
const NOTES: &str = "refs/notes/";
const TAG: &str = "tag";
const FIELDS: usize = 4;
const MOST_TAGS: usize = 8;
const SCAN: &[&str] = &["git", ".", "--no-banner", "--redact", "--ignore-gitleaks-allow"];
const EVERY_COMMIT: &[&str] = &["--full-history", "--text", "--diff-merges=remerge"];

pub struct Pushed {
    pub name: String,
    pub tip: String,
    pub replaced: Option<String>,
}

pub struct Remote<'a> {
    pub name: &'a str,
    pub address: &'a str,
}

pub struct Judging<'a> {
    pub scanner: &'a str,
    pub judge: &'a str,
    pub remote: Remote<'a>,
}

struct Tagged {
    faults: Vec<String>,
    texts: Vec<u8>,
}

fn object(hash: &str) -> Option<String> {
    hash.chars().any(|digit| digit != '0').then(|| hash.to_owned())
}

#[must_use]
pub fn told(lines: &str) -> Option<Vec<Pushed>> {
    let mut found = Vec::new();
    for line in lines.lines().filter(|line| !line.trim().is_empty()) {
        let mut fields = line.trim_end().rsplitn(FIELDS, ' ');
        let replaced = object(fields.next()?);
        let name = fields.next()?;
        let tip = fields.next()?;
        let _ours = fields.next()?;
        found.extend(object(tip).map(|tip| Pushed { name: name.to_owned(), tip, replaced }));
    }
    Some(found)
}

fn behind(text: &[u8]) -> Option<String> {
    let mut lines = text.split(|byte| *byte == b'\n');
    let object = lines.next()?.strip_prefix(b"object ")?;
    let kind = lines.next()?.strip_prefix(b"type ")?;
    (kind == TAG.as_bytes()).then(|| String::from_utf8_lossy(object).into_owned())
}

fn tags(root: &Path, pushed: &Pushed) -> io::Result<Vec<Vec<u8>>> {
    let mut texts = Vec::new();
    let mut tip = Some(pushed.tip.clone());
    while let Some(one) = tip.take() {
        if git(root, &["cat-file", "-t", &one])?.trim() != TAG {
            break;
        }
        if texts.len() == MOST_TAGS {
            return Err(io::Error::other(format!("{} {DEEP_TAG}", pushed.name)));
        }
        let text = git_bytes(root, &["cat-file", TAG, &one])?;
        tip = behind(&text);
        texts.push(text);
    }
    Ok(texts)
}

fn tag_faults(pushed: &Pushed, texts: &[Vec<u8>], words: &[String]) -> Vec<String> {
    let name = &pushed.name;
    let mut found = Vec::new();
    for raw in texts {
        let Stored { makers, text, .. } = commits::stored(raw);
        let numbers = made_by(&makers, words).into_iter().chain(held(&text, words));
        found.extend(numbers.map(|number| format!("the tag {name} holds private word {number} {LISTED}")));
        if names_machine(name, &text) {
            found.push(format!("the tag {name} {MACHINE_NAMED}"));
        }
    }
    found
}

fn tagged(root: &Path, pushed: &[Pushed], words: &[String]) -> Tagged {
    let mut found = Tagged { faults: Vec::new(), texts: Vec::new() };
    for one in pushed {
        let named = held(one.name.as_bytes(), words).into_iter();
        found.faults.extend(named.map(|number| format!("the name {} holds private word {number} {LISTED}", one.name)));
        match tags(root, one) {
            Ok(texts) => {
                found.faults.extend(tag_faults(one, &texts, words));
                found.texts.extend(texts.concat());
            }
            Err(error) => found.faults.extend(unreadable(&error)),
        }
    }
    found
}

fn unbarred(root: &Path, pushed: &[Pushed], judge: &str) -> io::Result<Vec<String>> {
    let head = git(root, &["rev-parse", "--quiet", "--verify", "HEAD"]).unwrap_or_default();
    let astray = staged::unrested(root)?;
    let passed = astray.is_empty() && stamp::stamped(root, judge);
    let mut found = Vec::new();
    for one in pushed.iter().filter(|one| !one.name.starts_with(NOTES)) {
        let commit = git(root, &["rev-parse", "--verify", &format!("{}^{{commit}}", one.tip)])?;
        let fresh = git(root, &[&["rev-list", "--max-count=1", commit.trim()], UNPUBLISHED].concat())?;
        let barred = passed && commit.trim() == head.trim();
        if !(fresh.trim().is_empty() || barred) {
            found.push(format!("{} {UNBARRED}", one.name));
        }
    }
    if !found.is_empty() {
        found.extend(astray);
    }
    Ok(found)
}

fn tracked(root: &Path, remote: &Remote<'_>) -> bool {
    let known = git(root, &["remote", "get-url", remote.name]).is_ok_and(|address| address.trim() == remote.address);
    known && git(root, &["check-ref-format", &format!("refs/remotes/{}/HEAD", remote.name)]).is_ok()
}

fn held_there(root: &Path, pushed: &[Pushed], remote: &Remote<'_>) -> Vec<String> {
    let mut found = vec!["--not".to_owned()];
    if tracked(root, remote) {
        found.push(format!("--remotes={}", remote.name));
    }
    let replaced: BTreeSet<&String> = pushed.iter().filter_map(|one| one.replaced.as_ref()).collect();
    let here = |hash: &str| git(root, &["cat-file", "-e", &format!("{hash}^{{commit}}")]).is_ok();
    found.extend(replaced.into_iter().filter(|hash| here(hash)).cloned());
    found
}

fn leaks(root: &Path, range: &[&str], texts: &[u8], scanner: &str) -> Vec<String> {
    let range = [EVERY_COMMIT, range].concat().join(" ");
    let mut scan = children::program(scanner);
    scan.args(SCAN).arg(format!("--log-opts={range}"));
    let changes = ended(scan.current_dir(root), ANSWER).map(|status| !status.success());
    let started = changes.map_err(|error| io::Error::other(fault(scanner, &error)));
    match started.and_then(|leaking| Ok(leaking || private::leaking(root, texts, scanner)?)) {
        Ok(false) => Vec::new(),
        Ok(true) => vec![LEAKING.to_owned()],
        Err(error) => vec![error.to_string()],
    }
}

fn unreadable(error: &io::Error) -> Vec<String> {
    vec![format!("what is pushed cannot be read, so it was not checked: {error}")]
}

#[must_use]
pub fn faults(root: &Path, lines: &str, judging: &Judging<'_>) -> Vec<String> {
    let Some(pushed) = told(lines) else { return vec![UNHEARD_PUSH.to_owned()] };
    if pushed.is_empty() {
        return Vec::new();
    }
    let words = match listed_words(root) {
        Ok(words) => words,
        Err(unlisted) => return vec![unlisted.to_string()],
    };
    let held = held_there(root, &pushed, &judging.remote);
    let range: Vec<&str> = pushed.iter().map(|one| one.tip.as_str()).chain(held.iter().map(String::as_str)).collect();
    let leaving = commits::leaving(root, &range, &words);
    let tagged = tagged(root, &pushed, &words);
    let mut found = [private::faults(root), leaving.faults, tagged.faults].concat();
    found.extend(unbarred(root, &pushed, judging.judge).unwrap_or_else(|error| unreadable(&error)));
    found.extend(leaks(root, &range, &[leaving.told, tagged.texts].concat(), judging.scanner));
    found
}
