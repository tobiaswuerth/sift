use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use crate::children;
use crate::commits::{self, Stored, Unpublished};
use crate::files::{git, git_fed};
use crate::machines::names_machine;
use crate::private::{self, LISTED, MACHINE_NAMED, held, listed_words, made_by};
use crate::staged;
use crate::stamp;
use crate::texts::nameless;
use crate::tips::{Tip, chains, tips};
use crate::waits::{ANSWER, ended, fault};

pub const UNHEARD_PUSH: &str = "what git told the push hook is no list of refs, so nothing of the push was read: push \
                          again, and report it if this stays";
pub const UNBARRED: &str = "holds commits that the address pushed to lacks, and the bar did not pass on it in this checkout, as it \
                            lies now and by this build of the gate tool: check it out, let the tree rest (what does \
                            not rest, if anything, is named below), run `cargo xtask bar`, and push again";
pub const LEAKING: &str = "the scan for secrets did not pass what is pushed, and says why above: where it found a \
                           secret, rewrite the commit before it is pushed, since what is once public stays so";
pub const UNASKED: &str = "the address pushed to did not say what it holds, so nobody knows which commits leave: see that \
                           `git ls-remote` with this address answers, and push again";
pub const MOVED_ON: &str = "of the address pushed to has moved on since it was last fetched, so nobody can tell which \
                         commits it lacks: fetch from it, and push again";
const THE_ADDRESS: &str = "ADDRESS";
pub const DEEP_TAG: &str = "stands behind more tags than are followed, so it was not read: tag the commit itself";
const BRANCHES: &str = "refs/heads/";
const TRACKING: &str = "refs/remotes/";
const DIRECTIONS: &[&str] = &[" (fetch)", " (push)"];
const NOTES: &str = "refs/notes/";
pub const NO_COMMIT: &str = "points at no commit that this repository holds, and what else it points at is read by no \
                             scan: put the text into a file, commit it and push that commit";
const FIELDS: usize = 4;
pub const NAMED_AT_ONCE: usize = 150;
const SCAN: &[&str] = &["git", ".", "--no-banner", "--redact", "--verbose", "--ignore-gitleaks-allow"];
const NAMED_COMMITS: &[&str] = &["--no-walk=unsorted", "--stdin"];
const EVERY_COMMIT: &[&str] = &["--no-walk=unsorted", "--text", "--diff-merges=remerge"];

pub struct Pushed {
    pub name: String,
    pub tip: String,
    pub replaced: Option<String>,
}

pub struct Judging<'a> {
    pub scanner: &'a str,
    pub judge: &'a str,
    pub address: &'a str,
}

struct HeldName {
    hash: String,
    name: String,
}

struct Leaving {
    moved: Option<String>,
    tips: Vec<Tip>,
    fresh: Vec<String>,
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

fn name_faults(pushed: &[Pushed], tips: &[Tip], words: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (Pushed { name, .. }, tip) in pushed.iter().zip(tips) {
        let numbers = held(name.as_bytes(), words).into_iter();
        found.extend(numbers.map(|number| format!("the name {name} holds private word {number} {LISTED}")));
        found.extend(tip.commit.is_none().then(|| format!("{name} {NO_COMMIT}")));
    }
    found
}

fn tagged(root: &Path, pushed: &[Pushed], tips: &[Tip], words: &[String]) -> io::Result<Tagged> {
    let tags: Vec<&Pushed> = pushed.iter().zip(tips).filter(|(_, tip)| tip.tagged).map(|(one, _)| one).collect();
    let mut found = Tagged { faults: Vec::new(), texts: Vec::new() };
    for (one, chain) in tags.iter().zip(chains(root, &hashes(&tags))?) {
        if chain.followed() {
            found.faults.extend(tag_faults(one, &chain.texts, words));
            found.texts.extend(chain.texts.concat());
        } else {
            found.faults.extend(unreadable(&io::Error::other(format!("{} {DEEP_TAG}", one.name))));
        }
    }
    Ok(found)
}

fn unbarred(root: &Path, pushed: &[Pushed], leaving: &Leaving, judge: &str) -> io::Result<Vec<String>> {
    let head = git(root, &["rev-parse", "--quiet", "--verify", "HEAD"]).unwrap_or_default();
    let astray = staged::unrested(root)?;
    let passed = astray.is_empty() && stamp::stamped(root, judge);
    let fresh: BTreeSet<&String> = leaving.fresh.iter().collect();
    let lacked = |tip: &Tip| tip.commit.as_ref().is_some_and(|commit| fresh.contains(commit));
    let barred = |tip: &Tip| passed && tip.commit.as_deref() == Some(head.trim());
    let named = pushed.iter().zip(&leaving.tips).filter(|(one, _)| !one.name.starts_with(NOTES));
    let unready = named.filter(|(_, tip)| lacked(tip) && !barred(tip));
    let mut found: Vec<String> = unready.map(|(one, _)| format!("{} {UNBARRED}", one.name)).collect();
    if !found.is_empty() {
        found.extend(astray);
    }
    Ok(found)
}

fn answered(root: &Path, address: &str) -> io::Result<Vec<HeldName>> {
    let unsaid =
        |error: io::Error| io::Error::other(format!("{UNASKED}: {}", error.to_string().replace(address, THE_ADDRESS)));
    let answer = git(root, &["ls-remote", "--", address]).map_err(unsaid)?;
    let named = answer.lines().filter_map(|line| line.split_once('\t'));
    Ok(named.map(|(hash, name)| HeldName { hash: hash.to_owned(), name: name.to_owned() }).collect())
}

fn remotes(root: &Path, address: &str) -> io::Result<BTreeSet<String>> {
    let listed = git(root, &["remote", "--verbose"])?;
    let at = |place: &str| {
        place.strip_prefix(address).is_some_and(|rest| DIRECTIONS.iter().any(|direction| rest.starts_with(direction)))
    };
    let named = listed.lines().filter_map(|line| line.split_once('\t')).filter(|(_, place)| at(place));
    Ok(named.map(|(name, _)| name.to_owned()).collect())
}

fn moved(root: &Path, address: &str, answer: &[HeldName]) -> io::Result<Option<String>> {
    let hashes: Vec<&str> = answer.iter().map(|held| held.hash.as_str()).collect();
    let lacked = answer.iter().zip(tips(root, &hashes)?).filter(|(_, tip)| tip.commit.is_none());
    let tracking = git(root, &["for-each-ref", "--format=%(refname)", TRACKING])?;
    let tracking: BTreeSet<&str> = tracking.lines().collect();
    let remotes = remotes(root, address)?;
    let followed =
        |branch: &str| remotes.iter().any(|remote| tracking.contains(format!("{TRACKING}{remote}/{branch}").as_str()));
    let found = lacked.map(|(held, _)| &held.name).find(|name| name.strip_prefix(BRANCHES).is_some_and(followed));
    Ok(found.cloned())
}

fn hashes<'a>(pushed: &[&'a Pushed]) -> Vec<&'a str> {
    pushed.iter().map(|one| one.tip.as_str()).collect()
}

fn leaving(root: &Path, pushed: &[Pushed], address: &str) -> io::Result<Leaving> {
    let answer = answered(root, address)?;
    let tips = tips(root, &hashes(&pushed.iter().collect::<Vec<_>>()))?;
    let replaced = pushed.iter().filter_map(|one| one.replaced.as_ref());
    let held: BTreeSet<&String> = answer.iter().map(|held| &held.hash).chain(replaced).collect();
    let sought: BTreeSet<&String> = tips.iter().filter_map(|tip| tip.commit.as_ref()).collect();
    let excluded = held.iter().map(|hash| format!("^{hash}\n"));
    let asked: Vec<String> = sought.iter().map(|commit| format!("{commit}\n")).chain(excluded).collect();
    let listed = git_fed(root, &["rev-list", "--ignore-missing", "--stdin"], &asked.concat())?;
    let fresh: Vec<String> = String::from_utf8_lossy(&listed).lines().map(str::to_owned).collect();
    let moved = if fresh.is_empty() { None } else { moved(root, address, &answer)? };
    Ok(Leaving { moved, tips, fresh })
}

fn read(root: &Path, fresh: &[String], words: &[String]) -> Unpublished {
    if fresh.is_empty() {
        return Unpublished { faults: Vec::new(), told: Vec::new() };
    }
    commits::leaving(root, NAMED_COMMITS, &(fresh.join("\n") + "\n"), words)
}

fn part_leaks(root: &Path, commits: &[String], scanner: &str) -> io::Result<bool> {
    let range = [&EVERY_COMMIT.join(" "), &commits.join(" ")].map(String::as_str).join(" ");
    let mut scan = children::program(scanner);
    scan.args(SCAN).arg(format!("--log-opts={range}"));
    let status = ended(scan.current_dir(root), ANSWER).map_err(|error| io::Error::other(fault(scanner, &error)))?;
    Ok(!status.success())
}

fn leaking(root: &Path, fresh: &[String], texts: &[u8], scanner: &str) -> io::Result<bool> {
    let mut found = false;
    for commits in fresh.chunks(NAMED_AT_ONCE) {
        found |= part_leaks(root, commits, scanner)?;
    }
    Ok(private::leaking(root, texts, scanner)? || found)
}

fn leaks(root: &Path, fresh: &[String], texts: &[u8], scanner: &str) -> Vec<String> {
    match leaking(root, fresh, texts, scanner) {
        Ok(false) => Vec::new(),
        Ok(true) => vec![LEAKING.to_owned()],
        Err(error) => vec![error.to_string()],
    }
}

fn unreadable(error: &io::Error) -> Vec<String> {
    vec![format!("what is pushed cannot be read, so it was not checked: {error}")]
}

fn judged(root: &Path, pushed: &[Pushed], judging: &Judging<'_>) -> io::Result<Vec<String>> {
    let words = match listed_words(root) {
        Ok(words) => words,
        Err(unlisted) => return Ok(vec![unlisted.to_string()]),
    };
    let leaving = leaving(root, pushed, judging.address)?;
    if let Some(name) = leaving.moved {
        return Ok(vec![format!("{name} {MOVED_ON}")]);
    }
    let tagged = tagged(root, pushed, &leaving.tips, &words)?;
    let Unpublished { faults, told } = read(root, &leaving.fresh, &words);
    let named = name_faults(pushed, &leaving.tips, &words);
    let mut found = [private::faults(root), faults, named, tagged.faults].concat();
    found.extend(unbarred(root, pushed, &leaving, judging.judge).unwrap_or_else(|error| unreadable(&error)));
    found.extend(leaks(root, &leaving.fresh, &[told, tagged.texts].concat(), judging.scanner));
    Ok(found)
}

#[must_use]
pub fn faults(root: &Path, lines: &str, judging: &Judging<'_>) -> Vec<String> {
    let Some(pushed) = told(lines) else { return vec![UNHEARD_PUSH.to_owned()] };
    if pushed.is_empty() {
        return Vec::new();
    }
    let found = judged(root, &pushed, judging).unwrap_or_else(|error| unreadable(&error));
    found.iter().map(|fault| nameless(fault)).collect()
}
