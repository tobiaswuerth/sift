use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::excused::{self, Expected};
use crate::ledger::{self, Column, Known};
use crate::mutations::{self, Fate, Mutation};
use crate::seal::{self, hashed};
use crate::syntax::Platform;
use crate::tries::{Halt, MOVED_BENEATH, Tool, printed, readable, tried};
use crate::{recording, sources, syntax};

pub const LEDGER: &str = "the ledger";
const SHOWN: usize = 30;
const BURNED: usize = 5;
const FUNCTIONS_AT_ONCE: usize = 64;
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const STAYING: &str =
    "mutants of inherited functions survived: they stay debt until a test tells them from the original";
const UNTRIED: &str = "mutants have no outcome in the report, or their tests could not be started: the functions that \
                       hold them stay as they were";
const UNBUILT: &str = "mutants were not built and no fault of the compiler says why: their logs lie in \
                       target/mutants.out/log only until the next part or run replaces them, and `cargo xtask prove \
                       PACKAGE` runs what is still owed again and brings them back";
const IDLE: &str = "functions have no mutant that runs: the tool finds none in them, or the compiler refuses each";
const WRONG_HOST: &str = "mutants for one platform run on a host of that platform: the Linux-only ones run in WSL";
const WHOLE_TREE: &str = "the packages of this tree";
const HERE_ALONE: &str = "built on this platform alone";
const MUTANTS_LISTED: &str = "the mutants that cargo mutants lists";
const UNATTACKED: &str = "functions changed since they were last attacked: an agent of another model attacks them \
                          through the real entry points, then the reviewer records it with \
                          `cargo xtask attest PACKAGE BY COMMIT`";

const UNADOPTED: &str = "has no ledger: where it had one, the reviewer restores its file under proof/ledger/ from \
                         git, and where it is new, adopts it with `cargo xtask adopt PACKAGE`";
const HISTORY: &str = "the history of the ledger";
const UNOWING: &str = "holds what the tests share: its functions owe neither mutants nor an attack, so nothing is \
                       recorded for it";

pub fn surveyed(root: &Path, say: &mut dyn FnMut(&str)) -> Option<Vec<Known>> {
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

pub fn tell<'l>(lines: impl Iterator<Item = &'l str>, sentence: &str, say: &mut dyn FnMut(&str)) {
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
                Some(Fate::Lagged | Fate::Unstarted | Fate::Survived | Fate::Unbuilt | Fate::Untried) => continue,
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

fn unchanged(root: &Path, chosen: &[&Known]) -> bool {
    let now = surveyed(root, &mut |_| ()).unwrap_or_default();
    chosen.iter().all(|one| now.contains(one))
}

fn mutated<'a>(
    tool: &Tool<'_>,
    chosen: &[&'a Known],
    surviving: &str,
    say: &mut dyn FnMut(&str),
) -> Result<Proved<'a>, Halt> {
    let before = printed(tool, say).ok_or(Halt::Run)?;
    if !unchanged(tool.root, chosen) {
        say(MOVED_BENEATH);
        return Err(Halt::Run);
    }
    let files: BTreeSet<&str> = chosen.iter().map(|one| one.path.as_str()).collect();
    let files: Vec<String> = files.into_iter().map(str::to_owned).collect();
    let listing = readable((tool.list)(tool.root, &files), MUTANTS_LISTED, say).ok_or(Halt::Part)?;
    let found = readable(mutations::gathered(chosen, &listing), MUTANTS_LISTED, say).ok_or(Halt::Part)?;
    let expected = excused::expected(chosen, &found, tool.excused);
    let judged = Judged { found: &found, fates: tried(tool, &found, &before, say)?, expected };
    let mut open = Vec::new();
    for (fate, sentence) in [(Fate::Survived, surviving), (Fate::Unbuilt, UNBUILT), (Fate::Untried, UNTRIED)] {
        let left = judged.left(fate);
        for one in &left {
            say(one.line());
        }
        if !left.is_empty() {
            say(sentence);
        }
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
    Ok(Proved { proven, sound })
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

fn part_proven(tool: &Tool<'_>, known: &[Known], part: &[&Known], say: &mut dyn FnMut(&str)) -> Result<usize, Halt> {
    let run = mutated(tool, part, SURVIVED, say)?;
    if settled(tool, known, &run.proven, say) { Ok(run.proven.len()) } else { Err(Halt::Run) }
}

fn proven(tool: &Tool<'_>, known: &[Known], chosen: &[&Known], say: &mut dyn FnMut(&str)) -> bool {
    if chosen.is_empty() {
        return true;
    }
    let all = chosen.len();
    say(&format!("{all} functions are mutated"));
    let parts = all.div_ceil(FUNCTIONS_AT_ONCE);
    let mut count: usize = 0;
    for (number, part) in (1_usize..).zip(chosen.chunks(FUNCTIONS_AT_ONCE)) {
        if parts > 1 {
            say(&format!("part {number} of {parts}: {} functions", part.len()));
        }
        match part_proven(tool, known, part, say) {
            Ok(more) => count = count.saturating_add(more),
            Err(Halt::Part) if parts > 1 => {
                say(&format!("part {number} of {parts} could not be run: its functions stay owed"));
            }
            Err(Halt::Part) => {}
            Err(Halt::Run) => break,
        }
    }
    if count > 0 && count < all {
        say(&format!("recorded as proven: {count} of {all} functions; the others stay owed"));
    }
    count == all
}

fn idle(whose: &str, functions: usize, elsewhere: usize, say: &mut dyn FnMut(&str)) -> bool {
    say(&if elsewhere == 0 {
        format!("{whose}: {functions} functions, and none owes its mutants")
    } else {
        format!(
            "{whose}: {functions} functions, and none that this platform builds owes its mutants; {elsewhere} that \
             only another platform builds do: `cargo xtask mutants PLATFORM` runs them there"
        )
    });
    true
}

pub fn recorded(written: &std::io::Result<()>, what: &str, say: &mut dyn FnMut(&str)) -> bool {
    if let Err(error) = written {
        say(&format!("{what} cannot be written: {error}"));
    }
    written.is_ok()
}

pub fn named<'a>(known: &'a [Known], package: &str, say: &mut dyn FnMut(&str)) -> Vec<&'a Known> {
    let own: Vec<&Known> = known.iter().filter(|one| one.package == package).collect();
    if ledger::UNPROVEN.contains(&package) {
        say(&format!("{package} {UNOWING}"));
    } else if own.is_empty() {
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

#[must_use]
pub fn within(known: Vec<Known>, packages: &[&str]) -> Vec<Known> {
    known.into_iter().filter(|one| packages.is_empty() || packages.contains(&one.package.as_str())).collect()
}

pub fn mutants(tool: &Tool<'_>, packages: &[&str], say: &mut dyn FnMut(&str)) -> bool {
    let root = tool.root;
    let Some(known) = surveyed(root, say).map(|known| within(known, packages)) else { return false };
    if unadopted(root, &known, say) {
        return false;
    }
    let Some(owed) = readable(ledger::owed(root, &known, Column::Mutants), LEDGER, say) else { return false };
    let (chosen, elsewhere): (Vec<&Known>, Vec<&Known>) = owed.into_iter().partition(|one| host_built(one));
    let burning = if packages.is_empty() { debt_chosen(root, &known) } else { Ok(Vec::new()) };
    let Some(debt) = readable(burning, LEDGER, say) else { return false };
    if chosen.is_empty() && debt.is_empty() {
        let whose = if packages.is_empty() { WHOLE_TREE.to_owned() } else { packages.join(", ") };
        return idle(&whose, known.len(), elsewhere.len(), say);
    }
    proven(tool, &known, &chosen, say) && burned(tool, &known, &debt, say)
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
    if chosen.is_empty() {
        return idle(HERE_ALONE, known.iter().filter(|one| one.platform == target).count(), 0, say);
    }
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

fn burned(tool: &Tool<'_>, known: &[Known], chosen: &[&Known], say: &mut dyn FnMut(&str)) -> bool {
    if chosen.is_empty() {
        return true;
    }
    say(&format!("{} inherited functions are mutated to burn down the debt", chosen.len()));
    let Ok(run) = mutated(tool, chosen, STAYING, say) else { return false };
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
    let functions = named(&known, package, say).len();
    if functions == 0 {
        return false;
    }
    let Some(waiting) = readable(ledger::waiting(tool.root, &known, Column::Mutants), LEDGER, say) else {
        return false;
    };
    let own = waiting.into_iter().filter(|one| one.package == package);
    let (chosen, elsewhere): (Vec<&Known>, Vec<&Known>) = own.partition(|one| host_built(one));
    if chosen.is_empty() {
        return idle(package, functions, elsewhere.len(), say);
    }
    proven(tool, &known, &chosen, say)
}

fn restorable(package: &str) -> String {
    let place = ledger::place(package);
    format!(
        "{package} had a ledger, as git's history or {} shows, and adopted anew it would count what it owes as \
         inherited: restore {place} from the last commit that holds it, the first that `git log --all \
         --full-history --diff-filter=d -- {place}` names",
        ledger::ATTACKS
    )
}

pub fn adopt(root: &Path, named_as: &str, say: &mut dyn FnMut(&str)) -> bool {
    let package = named_as.strip_suffix('/').unwrap_or(named_as);
    let Some(known) = surveyed(root, say) else { return false };
    if named(&known, package, say).is_empty() {
        return false;
    }
    let Some(lost) = readable(ledger::lost(root, package), HISTORY, say) else { return false };
    if lost {
        say(&restorable(package));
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

struct Owing {
    fresh: usize,
    inherited: usize,
}

fn owing(root: &Path, known: &[Known], package: &str, column: Column) -> std::io::Result<Owing> {
    let fresh = ledger::owed(root, known, column)?.iter().filter(|one| one.package == package).count();
    Ok(Owing { fresh, inherited: ledger::inherited(root, known, package, column)?.len() })
}

pub fn debt(root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(root, say) else { return false };
    for package in ledger::packages(&known) {
        if !ledger::adopted(root, package) {
            say(&format!("{package} {UNADOPTED}"));
            continue;
        }
        let owing = |column| owing(root, &known, package, column);
        let Some(mutants) = readable(owing(Column::Mutants), LEDGER, say) else { return false };
        let Some(attack) = readable(owing(Column::Attack), LEDGER, say) else { return false };
        say(&format!(
            "{package}: mutants are owed by {} functions that are new or changed and {} inherited ones, an attack by {} \
             and {}",
            mutants.fresh, mutants.inherited, attack.fresh, attack.inherited
        ));
    }
    true
}
