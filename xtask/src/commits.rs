use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::files::{git, git_fed};
use crate::machines::names_machine;
use crate::private::{self, IDENTITY, LISTED, WIDE, held, listed_words, made_by, refused};
use crate::texts::wide_marked;

pub const REWRITE: &str = "rewrite the commit before it is pushed, since what is once public stays so";
pub const MANY_PARENTS: &str = "has more than two parents, and what such a merge itself adds is read by no check: \
                                merge two at a time";
pub const UNSHOWN: &str = "was not shown by git with what it changes, so it was not read: look for a setting of git \
                           that changes what `git log` prints";
const UNPUBLISHED: &[&str] = &["--not", "--remotes"];
const MESSAGE: &str = "its message";
const COMMIT_MARK: u8 = 1;
const HEAD: &str = "HEAD";
const MOST_MERGED: usize = 2;
const RAW_COMMITS: &[&str] = &["rev-list", "--header"];
const LOGGED: &[&str] =
    &["-c", "core.quotePath=false", "-c", "log.showSignature=false", "-c", "log.showRoot=true", "log"];
const PATCHES: &[&str] = &[
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--text",
    "--unified=0",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--diff-merges=remerge",
    "--patch",
    "--format=%x01%H",
];
const NAMES: &[&str] = &["--name-only", "--no-renames", "--diff-filter=d", "--diff-merges=remerge", "--format=%x01%H"];
const FIRST_LINE: &[u8] = b"+1";
const HUNK_GAP: &[u8] = b"@@\n";
const LONGEST_CUT: usize = 3;
const PARENT: &[u8] = b"parent ";
const MAKER_HEADS: &[&[u8]] = &[b"author ", b"committer ", b"tagger "];
const HASH_HEADS: &[&[u8]] = &[b"tree ", PARENT, b"object ", b"mergetag object ", b"encoding "];
const SIGNED_HEADS: &[&[u8]] = &[b"gpgsig ", b"gpgsig-sha256 "];

pub struct Stored {
    pub makers: Vec<u8>,
    pub text: Vec<u8>,
    pub parents: usize,
}

pub struct Commit {
    pub hash: String,
    pub makers: Vec<u8>,
    pub parents: usize,
    pub shown: bool,
    pub named: Vec<Vec<u8>>,
    pub added: BTreeMap<String, Vec<u8>>,
    pub wide: Vec<String>,
}

struct Patched {
    added: BTreeMap<String, Vec<u8>>,
    wide: Vec<String>,
}

pub struct Logs<'a> {
    pub stored: &'a [u8],
    pub patches: &'a [u8],
    pub names: &'a [u8],
}

struct Logged {
    patches: Vec<u8>,
    names: Vec<u8>,
}

pub struct Unpublished {
    pub faults: Vec<String>,
    pub told: Vec<u8>,
}

fn begins(line: &[u8], heads: &[&[u8]]) -> bool {
    heads.iter().any(|head| line.starts_with(head))
}

#[must_use]
pub fn stored(raw: &[u8]) -> Stored {
    let mut found = Stored { makers: Vec::new(), text: Vec::new(), parents: 0 };
    let mut lines = raw.split(|byte| *byte == b'\n');
    let mut signed = false;
    for line in lines.by_ref().take_while(|line| !line.is_empty()) {
        let within = line.strip_prefix(b" ");
        let line = within.unwrap_or(line);
        signed = if within.is_some() { signed } else { begins(line, SIGNED_HEADS) };
        found.parents = found.parents.saturating_add(usize::from(within.is_none() && line.starts_with(PARENT)));
        let into = if begins(line, MAKER_HEADS) { &mut found.makers } else { &mut found.text };
        if !signed && !begins(line, HASH_HEADS) {
            into.extend_from_slice(line);
            into.push(b'\n');
        }
    }
    for line in lines {
        found.text.extend_from_slice(line);
        found.text.push(b'\n');
    }
    found
}

fn by_commit(logged: &[u8]) -> BTreeMap<&[u8], Vec<&[u8]>> {
    let mut found: BTreeMap<&[u8], Vec<&[u8]>> = BTreeMap::new();
    let mut commit: &[u8] = &[];
    for line in logged.split(|byte| *byte == b'\n') {
        commit = line.strip_prefix(&[COMMIT_MARK]).unwrap_or(commit);
        let lines = found.entry(commit).or_default();
        if !line.starts_with(&[COMMIT_MARK]) {
            lines.push(line);
        }
    }
    found
}

#[must_use]
pub fn read(logs: &Logs<'_>) -> Vec<Commit> {
    let (patches, names) = (by_commit(logs.patches), by_commit(logs.names));
    let records = logs.stored.split(|byte| *byte == 0).filter(|record| !record.is_empty());
    let commits = records.map(|record| {
        let mut parts = record.splitn(2, |byte| *byte == b'\n');
        let hash = parts.next().unwrap_or_default();
        let Stored { makers, text, parents } = stored(parts.next().unwrap_or_default());
        let patch = patches.get(hash);
        let listed = names.get(hash).into_iter().flatten().filter(|name| !name.is_empty());
        let Patched { added, wide } = patched(text, patch.map_or(&[][..], Vec::as_slice));
        Commit {
            hash: String::from_utf8_lossy(hash).into_owned(),
            makers,
            parents,
            shown: patch.is_some(),
            named: listed.map(|name| name.to_vec()).collect(),
            added,
            wide,
        }
    });
    commits.collect()
}

fn told(root: &Path, range: &[&str], named: &str) -> io::Result<Vec<u8>> {
    if range.first() == Some(&HEAD) && git(root, &["rev-parse", "--quiet", "--verify", HEAD]).is_err() {
        return Ok(Vec::new());
    }
    git_fed(root, &[RAW_COMMITS, range].concat(), named)
}

fn begins_the_file(hunk: &[u8]) -> bool {
    let place = hunk.split(|byte| *byte == b' ').nth(2).unwrap_or_default();
    place.split(|byte| *byte == b',').next() == Some(FIRST_LINE)
}

fn opens_wide(added: &[u8]) -> bool {
    let first = added.windows(HUNK_GAP.len()).position(|part| part == HUNK_GAP).unwrap_or(added.len());
    (0..=LONGEST_CUT).any(|cut| added.get(..first.saturating_sub(cut)).is_some_and(wide_marked))
}

fn patched(message: Vec<u8>, patch: &[&[u8]]) -> Patched {
    let mut found = Patched { added: BTreeMap::from([(MESSAGE.to_owned(), message)]), wide: Vec::new() };
    let mut place = String::new();
    let mut heading = false;
    for line in patch {
        if line.starts_with(b"diff --git ") {
            heading = true;
        } else if line.starts_with(b"@@ ") {
            heading = false;
            found.wide.extend(begins_the_file(line).then(|| place.clone()));
            found.added.entry(place.clone()).and_modify(|text| text.extend_from_slice(HUNK_GAP));
        } else if heading {
            if let Some(named) = line.strip_prefix(b"+++ ") {
                let named = String::from_utf8_lossy(named.strip_prefix(b"b/").unwrap_or(named));
                named.trim_end_matches('\t').clone_into(&mut place);
            }
        } else if let Some(text) = line.strip_prefix(b"+") {
            let under = found.added.entry(place.clone()).or_default();
            under.extend_from_slice(text);
            under.push(b'\n');
        }
    }
    found.wide.retain(|named| found.added.get(named).is_some_and(|added| opens_wide(added)));
    found
}

fn unread(commit: &Commit) -> Option<String> {
    let Commit { hash, parents, shown, .. } = commit;
    if *parents > MOST_MERGED {
        return Some(format!("commit {hash} {MANY_PARENTS}"));
    }
    (!shown).then(|| format!("commit {hash} {UNSHOWN}"))
}

fn commit_faults(commit: &Commit, words: &[String]) -> Vec<String> {
    let Commit { hash, makers, named, added, wide, .. } = commit;
    let adds = |number: usize, place: &str| {
        format!("commit {hash} adds private word {number} {LISTED}, in {place}: {REWRITE}")
    };
    let mut found: Vec<String> = unread(commit).into_iter().collect();
    found.extend(made_by(makers, words).into_iter().map(|number| adds(number, IDENTITY)));
    for path in named {
        let place = format!("the name of {}", String::from_utf8_lossy(path));
        found.extend(held(path, words).into_iter().map(|number| adds(number, &place)));
    }
    found.extend(wide.iter().map(|place| format!("commit {hash} adds {place}, which {WIDE}, and {REWRITE}")));
    for (place, text) in added {
        found.extend(refused(place, text, words).into_iter().map(|number| adds(number, place)));
        if names_machine(place, text) {
            found.push(format!("commit {hash} names a folder of a machine in {place}: {REWRITE}"));
        }
    }
    found
}

#[must_use]
pub fn leaving(root: &Path, range: &[&str], named: &str, words: &[String]) -> Unpublished {
    let read = told(root, range, named).and_then(|told| {
        let logs = logged(root, &told, range, named)?;
        let faults = log_faults(&Logs { stored: &told, patches: &logs.patches, names: &logs.names }, words);
        Ok(Unpublished { faults, told })
    });
    read.unwrap_or_else(|error| Unpublished {
        faults: vec![format!("the commits that are not published cannot be read: {error}")],
        told: Vec::new(),
    })
}

#[must_use]
pub fn log_faults(logs: &Logs<'_>, words: &[String]) -> Vec<String> {
    read(logs).iter().flat_map(|commit| commit_faults(commit, words)).collect()
}

fn logged(root: &Path, told: &[u8], range: &[&str], named: &str) -> io::Result<Logged> {
    if told.is_empty() {
        return Ok(Logged { patches: Vec::new(), names: Vec::new() });
    }
    let log = |form: &[&str]| git_fed(root, &[LOGGED, form, range].concat(), named);
    Ok(Logged { patches: log(PATCHES)?, names: log(NAMES)? })
}

#[must_use]
pub fn faults(root: &Path, words: &[String]) -> Vec<String> {
    leaving(root, &[&[HEAD], UNPUBLISHED].concat(), "", words).faults
}

#[must_use]
pub fn all_faults(root: &Path) -> Vec<String> {
    match listed_words(root) {
        Ok(words) => [private::faults(root), faults(root, &words)].concat(),
        Err(unlisted) => vec![unlisted.to_string()],
    }
}
