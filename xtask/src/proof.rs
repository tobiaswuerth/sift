use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crate::excused::{self, Excused, Expected};
use crate::files::git;
use crate::ledger::{self, Column, Known};
use crate::mutations::{self, Fate, Mutation, Selection};
use crate::seal::{self, hashed};
use crate::syntax::Platform;
use crate::turns::{Clock, Wall};
use crate::{recording, sources, syntax};

const ATTACKS: &str = "proof/attacks.txt";
const LEDGER: &str = "the ledger";
const SHOWN: usize = 30;
const BURNED: usize = 5;
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const STAYING: &str =
    "mutants of inherited functions survived: they stay debt until a test tells them from the original";
const UNTRIED: &str = "mutants have no outcome in the report: the functions that hold them stay as they were";
const UNBUILT: &str = "mutants were not built and no fault of the compiler says why: read their logs in \
                       target/mutants.out/log, mend the cause and run again";
const IDLE: &str = "functions have no mutant that runs: the tool finds none in them, or the compiler refuses each";
const WRONG_HOST: &str = "mutants for one platform run on a host of that platform: the Linux-only ones run in WSL";
const MUTANTS_LISTED: &str = "the mutants that cargo mutants lists";
const UNATTACKED: &str = "functions changed since they were last attacked: an agent of another model attacks them \
                          through the real entry points, then the reviewer records it with \
                          `cargo xtask attest PACKAGE BY COMMIT`";
const NAMELESS: &str = "say who attacked: `cargo xtask attest PACKAGE BY COMMIT`";
pub const CHANGED_SINCE: &str = "changed since the attack, which therefore does not cover the package as it stands: \
                                 attest in a checkout of the commit that was attacked, before its mends, or have the \
                                 package attacked again";

pub struct Attack<'a> {
    pub package: &'a str,
    pub by: &'a str,
    pub commit: &'a str,
}

pub struct Tool<'a> {
    pub root: &'a Path,
    pub list: &'a dyn Fn(&Path, &[String]) -> io::Result<String>,
    pub mutate: &'a dyn Fn(&Path, &Selection) -> io::Result<i32>,
    pub excused: &'a [Excused],
    pub clock: &'a dyn Clock,
}

impl<'a> Tool<'a> {
    #[must_use]
    pub fn installed(root: &'a Path) -> Self {
        Self {
            root,
            list: &mutations::listing,
            mutate: &mutations::cargo_mutants,
            excused: excused::EXCUSED,
            clock: &Wall,
        }
    }
}

const CAUGHT: i32 = 0;
const MISSED: i32 = 2;
const TIMED_OUT: i32 = 3;
const UNSOUND: i32 = 4;

const UNADOPTED: &str = "has no ledger yet: the reviewer adopts it with `cargo xtask adopt PACKAGE`";

fn surveyed(root: &Path, say: &mut dyn FnMut(&str)) -> Option<Vec<Known>> {
    let sources = match sources::read(root) {
        Ok(sources) => sources,
        Err(error) => {
            say(&format!("the sources under {} cannot be read: {error}", root.display()));
            return None;
        }
    };
    let trees = syntax::parse(&sources);
    for fault in &trees.faults {
        say(fault);
    }
    trees.faults.is_empty().then(|| ledger::known(&trees.parsed))
}

fn titled(one: &Known) -> String {
    format!("{} {}", one.package, one.key)
}

fn tell<'l>(lines: impl Iterator<Item = &'l str>, sentence: &str, say: &mut dyn FnMut(&str)) {
    let lines: Vec<&str> = lines.collect();
    for line in lines.iter().take(SHOWN) {
        say(line);
    }
    let more = lines.len().saturating_sub(SHOWN);
    if more > 0 {
        say(&format!("and {more} more, not shown"));
    }
    if !lines.is_empty() {
        say(sentence);
    }
}

fn readable<T>(read: io::Result<T>, what: &str, say: &mut dyn FnMut(&str)) -> Option<T> {
    match read {
        Ok(value) => Some(value),
        Err(error) => {
            say(&format!("{what} cannot be read: {error}"));
            None
        }
    }
}

fn tried(tool: &Tool<'_>, found: &[Mutation<'_>], say: &mut dyn FnMut(&str)) -> Option<BTreeMap<String, Fate>> {
    if found.is_empty() {
        return Some(BTreeMap::new());
    }
    match (tool.mutate)(tool.root, &mutations::selection(found)) {
        Ok(CAUGHT | MISSED | TIMED_OUT) => {
            return readable(mutations::fates(tool.root), "the report of the mutants", say);
        }
        Ok(UNSOUND) => say("the tests fail before anything is mutated: make them pass first"),
        Ok(code) => say(&format!("cargo mutants ended with code {code}")),
        Err(error) => say(&format!("cargo mutants did not run: {error}")),
    }
    None
}

struct Judged<'f, 'a> {
    found: &'f [Mutation<'a>],
    fates: BTreeMap<String, Fate>,
    expected: Vec<Expected<'a>>,
}

impl<'f, 'a> Judged<'f, 'a> {
    fn fate(&self, line: &str) -> Fate {
        self.fates.get(line).copied().unwrap_or(Fate::Untried)
    }

    fn left(&self, wanted: Fate) -> Vec<&'f Mutation<'a>> {
        let excused = |one: &Mutation<'_>| {
            wanted == Fate::Survived && self.expected.iter().any(|entry| entry.line == Some(one.line()))
        };
        self.found.iter().filter(|one| self.fate(one.line()) == wanted && !excused(one)).collect()
    }

    fn stale(&self, say: &mut dyn FnMut(&str)) -> Vec<&'a Known> {
        let mut found = Vec::new();
        for entry in &self.expected {
            let said = match entry.line.map(|line| self.fate(line)) {
                None => "is excused and names no mutant of its function: correct its text or its occurrence in",
                Some(Fate::Caught | Fate::Refused) => "is excused and was caught: remove it from",
                Some(Fate::Survived | Fate::Unbuilt | Fate::Untried) => continue,
            };
            say(&format!("{}: `{}` {said} {}", entry.one.path, entry.mutant, excused::TABLE));
            found.push(entry.one);
        }
        found
    }

    fn ran(&self, one: &Known) -> bool {
        let run = |held: &Mutation<'_>| matches!(self.fate(held.line()), Fate::Caught | Fate::Survived);
        self.found.iter().any(|held| held.within(one) && run(held))
    }
}

struct Proved<'a> {
    proven: Vec<&'a Known>,
    sound: bool,
}

fn mutated<'a>(
    tool: &Tool<'_>,
    chosen: &[&'a Known],
    surviving: &str,
    say: &mut dyn FnMut(&str),
) -> Option<Proved<'a>> {
    let files: BTreeSet<&str> = chosen.iter().map(|one| one.path.as_str()).collect();
    let files: Vec<String> = files.into_iter().map(str::to_owned).collect();
    let listing = readable((tool.list)(tool.root, &files), MUTANTS_LISTED, say)?;
    let found = readable(mutations::gathered(chosen, &listing), MUTANTS_LISTED, say)?;
    let expected = excused::expected(chosen, &found, tool.excused);
    let judged = Judged { found: &found, fates: tried(tool, &found, say)?, expected };
    let mut open = Vec::new();
    for (fate, sentence) in [(Fate::Survived, surviving), (Fate::Unbuilt, UNBUILT), (Fate::Untried, UNTRIED)] {
        let left = judged.left(fate);
        tell(left.iter().map(|one| one.line()), sentence, say);
        open.push(left);
    }
    let stale = judged.stale(say);
    let closed = |one: &&Known| {
        !open.iter().flatten().any(|held| held.within(one)) && !stale.iter().any(|held| std::ptr::eq(*held, *one))
    };
    let proven: Vec<&Known> = chosen.iter().copied().filter(closed).collect();
    let idle: Vec<String> = proven.iter().filter(|one| !judged.ran(one)).map(|one| titled(one)).collect();
    tell(idle.iter().map(String::as_str), &format!("{} {IDLE}", idle.len()), say);
    let sound = stale.is_empty() && open.iter().skip(1).all(Vec::is_empty);
    Some(Proved { proven, sound })
}

fn settled(tool: &Tool<'_>, known: &[Known], proven: &[&Known], say: &mut dyn FnMut(&str)) -> bool {
    let root = tool.root;
    let packages: Vec<&str> = ledger::packages(known).into_iter().collect();
    let mut written = Ok(());
    let held = recording::patient(root, tool.clock, say, || {
        let live = surveyed(root, &mut |_| ()).map_or_else(Vec::new, |now| within(now, &packages));
        written = ledger::settle(root, &live, proven, Column::Mutants);
        true
    });
    held && recorded(&written, LEDGER, say)
}

fn proven(tool: &Tool<'_>, known: &[Known], chosen: &[&Known], say: &mut dyn FnMut(&str)) -> bool {
    if chosen.is_empty() {
        return true;
    }
    say(&format!("{} functions are mutated", chosen.len()));
    let Some(run) = mutated(tool, chosen, SURVIVED, say) else { return false };
    let whole = run.proven.len() == chosen.len();
    if !whole && !run.proven.is_empty() {
        say(&format!("recorded as proven: {} of {} functions; the others stay owed", run.proven.len(), chosen.len()));
    }
    settled(tool, known, &run.proven, say) && whole
}

fn recorded(written: &std::io::Result<()>, what: &str, say: &mut dyn FnMut(&str)) -> bool {
    if let Err(error) = written {
        say(&format!("{what} cannot be written: {error}"));
    }
    written.is_ok()
}

fn named<'a>(known: &'a [Known], package: &str, say: &mut dyn FnMut(&str)) -> Vec<&'a Known> {
    let own: Vec<&Known> = known.iter().filter(|one| one.package == package).collect();
    if own.is_empty() {
        say(&format!("{package} has no functions here: name a package by its folder, as crates/core or xtask"));
    }
    own
}

fn unadopted(root: &Path, known: &[Known], say: &mut dyn FnMut(&str)) -> bool {
    let missing: Vec<&str> =
        ledger::packages(known).into_iter().filter(|package| !ledger::adopted(root, package)).collect();
    for package in &missing {
        say(&format!("{package} {UNADOPTED}"));
    }
    !missing.is_empty()
}

fn within(known: Vec<Known>, packages: &[&str]) -> Vec<Known> {
    known.into_iter().filter(|one| packages.is_empty() || packages.contains(&one.package.as_str())).collect()
}

pub fn mutants(tool: &Tool<'_>, packages: &[&str], say: &mut dyn FnMut(&str)) -> bool {
    let root = tool.root;
    let Some(known) = surveyed(root, say).map(|known| within(known, packages)) else { return false };
    if unadopted(root, &known, say) {
        return false;
    }
    let Some(owed) = readable(ledger::owed(root, &known, Column::Mutants), LEDGER, say) else { return false };
    let chosen: Vec<&Known> = owed.into_iter().filter(|one| host_built(one)).collect();
    proven(tool, &known, &chosen, say) && (!packages.is_empty() || burned(tool, &known, say))
}

fn host_built(one: &Known) -> bool {
    one.platform.built_on(Platform::host())
}

pub fn platform_mutants(tool: &Tool<'_>, target: Platform, say: &mut dyn FnMut(&str)) -> bool {
    if target != Platform::host() {
        say(WRONG_HOST);
        return false;
    }
    let Some(known) = surveyed(tool.root, say) else { return false };
    for package in ledger::packages(&known) {
        let involved = known.iter().any(|one| one.package == package && one.platform == target);
        if involved && !ledger::adopted(tool.root, package) {
            say(&format!("{package} {UNADOPTED}"));
            return false;
        }
    }
    let Some(candidates) = readable(ledger::waiting(tool.root, &known, Column::Mutants), LEDGER, say) else {
        return false;
    };
    let chosen: Vec<&Known> = candidates.into_iter().filter(|one| one.platform == target).collect();
    proven(tool, &known, &chosen, say)
}

fn debt_chosen<'a>(root: &Path, known: &'a [Known]) -> std::io::Result<Vec<&'a Known>> {
    let seed = seal::fingerprint(root).unwrap_or_default();
    let mut debt = Vec::new();
    for package in ledger::packages(known) {
        debt.extend(
            ledger::inherited(root, known, package, Column::Mutants)?.into_iter().filter(|one| host_built(one)),
        );
    }
    debt.sort_by_key(|one| hashed(format!("{seed} {} {}", one.package, one.key).as_bytes()));
    debt.truncate(BURNED);
    Ok(debt)
}

fn burned(tool: &Tool<'_>, known: &[Known], say: &mut dyn FnMut(&str)) -> bool {
    let Some(chosen) = readable(debt_chosen(tool.root, known), LEDGER, say) else { return false };
    if chosen.is_empty() {
        return true;
    }
    say(&format!("{} inherited functions are mutated to burn down the debt", chosen.len()));
    let Some(run) = mutated(tool, &chosen, STAYING, say) else { return false };
    settled(tool, known, &run.proven, say) && run.sound
}

pub fn attack(root: &Path, packages: &[&str], say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(root, say).map(|known| within(known, packages)) else { return false };
    if unadopted(root, &known, say) {
        return false;
    }
    let Some(owed) = readable(ledger::owed(root, &known, Column::Attack), LEDGER, say) else { return false };
    let changed: Vec<String> = owed.iter().map(|one| titled(one)).collect();
    tell(changed.iter().map(String::as_str), &format!("{} {UNATTACKED}", owed.len()), say);
    owed.is_empty()
}

pub fn prove(tool: &Tool<'_>, package: &str, say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(tool.root, say) else { return false };
    if named(&known, package, say).is_empty() {
        return false;
    }
    let Some(waiting) = readable(ledger::waiting(tool.root, &known, Column::Mutants), LEDGER, say) else {
        return false;
    };
    let own = |one: &&Known| one.package == package && host_built(one);
    let chosen: Vec<&Known> = waiting.into_iter().filter(own).collect();
    proven(tool, &known, &chosen, say)
}

fn changed_since(root: &Path, attack: &Attack<'_>) -> io::Result<Vec<String>> {
    let differing = git(root, &["diff", "--name-only", attack.commit, "--", attack.package])?;
    let fresh = git(root, &["ls-files", "--others", "--exclude-per-directory=.gitignore", "--", attack.package])?;
    Ok(differing.lines().chain(fresh.lines()).map(str::to_owned).collect())
}

fn as_attacked(root: &Path, attack: &Attack<'_>, say: &mut dyn FnMut(&str)) -> bool {
    match changed_since(root, attack) {
        Ok(changed) => {
            tell(changed.iter().map(String::as_str), CHANGED_SINCE, say);
            changed.is_empty()
        }
        Err(error) => {
            say(&format!("{} cannot be compared with the commit that was attacked: {error}", attack.package));
            false
        }
    }
}

pub fn attest(root: &Path, attack: &Attack<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let Attack { package, by, commit } = attack;
    if by.trim().is_empty() {
        say(NAMELESS);
        return false;
    }
    let Some(known) = surveyed(root, say) else { return false };
    let all = named(&known, package, say);
    if all.is_empty() || !as_attacked(root, attack, say) {
        return false;
    }
    let noted = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join(ATTACKS))
        .and_then(|mut log| writeln!(log, "{package}: {} functions, attacked by {by} at {commit}", all.len()));
    recorded(&noted, ATTACKS, say) && recorded(&ledger::settle(root, &known, &all, Column::Attack), LEDGER, say)
}

pub fn adopt(root: &Path, package: &str, say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(root, say) else { return false };
    if named(&known, package, say).is_empty() {
        return false;
    }
    match ledger::adopt(root, &known, package) {
        Ok(added) => {
            say(&format!("{package}: {added} functions adopted as inherited"));
            true
        }
        Err(error) => recorded(&Err(error), LEDGER, say),
    }
}

pub fn debt(root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(root, say) else { return false };
    for package in ledger::packages(&known) {
        if !ledger::adopted(root, package) {
            say(&format!("{package} {UNADOPTED}"));
            continue;
        }
        let read = ledger::inherited(root, &known, package, Column::Mutants)
            .and_then(|mutants| Ok((mutants.len(), ledger::inherited(root, &known, package, Column::Attack)?.len())));
        let Some((mutants, attack)) = readable(read, LEDGER, say) else { return false };
        say(&format!("{package}: {mutants} functions never mutated, {attack} never attacked"));
    }
    true
}
