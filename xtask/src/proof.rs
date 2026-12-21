use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::excused::{self, Excused, Expected};
use crate::ledger::{self, Column, Known};
use crate::seal::{self, hashed};
use crate::syntax::Platform;
use crate::{sources, syntax};

const ATTACKS: &str = "proof/attacks.txt";
const LEDGER: &str = "the ledger";
const SHOWN: usize = 30;
const BURNED: usize = 5;
const JOBS: &str = "4";
const LONGEST_RUN: &str = "60";
const REPORT: &str = "target/mutants.out";
const LISTS: [&str; 2] = ["missed.txt", "timeout.txt"];
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const WRONG_HOST: &str = "mutants for one platform run on a host of that platform: the Linux-only ones run in WSL";
pub struct Selection {
    pub files: Vec<String>,
    pub pattern: String,
}

pub struct Tool<'a> {
    pub root: &'a Path,
    pub mutate: &'a dyn Fn(&Path, &Selection) -> Option<i32>,
    pub excused: &'a [Excused],
}

const CAUGHT: i32 = 0;
const MISSED: i32 = 2;
const TIMED_OUT: i32 = 3;
const UNSOUND: i32 = 4;

const SETTINGS: &[&str] = &[
    "mutants",
    "--no-shuffle",
    "--test-tool",
    "nextest",
    "--output",
    "target",
    "--jobs",
    JOBS,
    "--cap-lints",
    "true",
    "--gitignore",
    "true",
    "--minimum-test-timeout",
    LONGEST_RUN,
];

#[must_use]
pub fn arguments(selection: &Selection) -> Vec<String> {
    let files = selection.files.iter().flat_map(|file| ["--file", file.as_str()]);
    let chosen = SETTINGS.iter().copied().chain(files).chain(["--re", selection.pattern.as_str()]);
    chosen.map(str::to_owned).collect()
}

#[must_use]
pub fn cargo_mutants(root: &Path, selection: &Selection) -> Option<i32> {
    let mut command = Command::new("cargo");
    command.current_dir(root).env_remove("CARGO_TARGET_DIR");
    if let Some(worker) = worker_binary(root, std::env::var_os("CARGO_TARGET_DIR").as_deref()) {
        command.env("SIFT_TEST_MODEL", worker);
    }
    command.args(arguments(selection)).status().ok().and_then(|status| status.code())
}

pub fn worker_binary(root: &Path, target: Option<&OsStr>) -> Option<PathBuf> {
    let suffix = std::env::consts::EXE_SUFFIX;
    let base = target.map_or_else(|| root.join("target"), PathBuf::from);
    let path = base.join("debug").join(format!("sift-model{suffix}"));
    if !path.is_file() {
        let status = Command::new("cargo")
            .current_dir(root)
            .args(["build", "--locked", "--package", "sift-infer", "--bin", "sift-model"])
            .status()
            .ok()?;
        if !status.success() {
            return None;
        }
    }
    path.is_file().then_some(path)
}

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

fn spelled(known: &Known) -> String {
    let titled = known.key.split_once(' ').map_or(known.name.as_str(), |(_, titled)| titled);
    titled
        .rsplit_once("::")
        .map_or_else(|| titled.to_owned(), |(owner, name)| format!(r"{owner}(?:<[^>]*>)?>?::{name}"))
}

fn selection(chosen: &[&Known]) -> Selection {
    let spellings: BTreeSet<String> = chosen.iter().map(|known| spelled(known)).collect();
    let files: BTreeSet<&str> = chosen.iter().map(|known| known.path.as_str()).collect();
    let alternatives = spellings.into_iter().collect::<Vec<_>>().join("|");
    Selection {
        files: files.into_iter().map(str::to_owned).collect(),
        pattern: format!(r"(?:replace |in )(?:<impl .+? for )?(?:{alternatives})\b"),
    }
}

struct Survivors<'a> {
    seen: usize,
    held: Vec<&'a Known>,
}

fn survivors<'a>(
    tool: &Tool<'_>,
    chosen: &[&'a Known],
    expected: &mut Vec<Expected<'_>>,
    say: &mut dyn FnMut(&str),
) -> Survivors<'a> {
    let mut found = Survivors { seen: 0, held: Vec::new() };
    for list in LISTS {
        let listed = fs::read_to_string(tool.root.join(REPORT).join(list)).unwrap_or_default();
        let ours = listed.lines().map(|line| Survivor { line, held: holders(chosen, line) });
        let left: Vec<Survivor<'_, 'a>> =
            ours.filter(|one| !one.held.is_empty() && !excused::taken(expected, one.line)).collect();
        left.iter().take(SHOWN).for_each(|one| say(one.line));
        found.seen = found.seen.saturating_add(listed.lines().count());
        found.held.extend(left.into_iter().flat_map(|one| one.held));
    }
    found
}

struct Survivor<'l, 'a> {
    line: &'l str,
    held: Vec<&'a Known>,
}

fn holders<'a>(chosen: &[&'a Known], line: &str) -> Vec<&'a Known> {
    let Some((place, _)) = line.split_once(": ") else { return chosen.to_vec() };
    let mut parts = place.rsplitn(3, ':');
    let (Some(_), Some(number), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        return chosen.to_vec();
    };
    let Ok(number) = number.parse::<usize>() else { return chosen.to_vec() };
    let path = path.replace('\\', "/");
    let index = number.saturating_sub(1);
    chosen.iter().copied().filter(|one| one.path == path && one.lines.contains(&index)).collect()
}

enum Verdict {
    Caught,
    Survived,
    Broken,
}

fn verdict(code: Option<i32>, say: &mut dyn FnMut(&str)) -> Verdict {
    match code {
        Some(CAUGHT) => return Verdict::Caught,
        Some(MISSED | TIMED_OUT) => return Verdict::Survived,
        Some(UNSOUND) => say("the tests fail before anything is mutated: make them pass first"),
        Some(code) => say(&format!("cargo mutants ended with code {code}")),
        None => say("cargo mutants did not start: install it as AGENTS.md says"),
    }
    Verdict::Broken
}

struct Proved<'a> {
    proven: Vec<&'a Known>,
    whole: bool,
}

fn mutated<'a>(tool: &Tool<'_>, chosen: &[&'a Known], say: &mut dyn FnMut(&str)) -> Option<Proved<'a>> {
    let mut expected = excused::expected(chosen, tool.excused);
    let found = match verdict((tool.mutate)(tool.root, &selection(chosen)), say) {
        Verdict::Caught => Survivors { seen: 1, held: Vec::new() },
        Verdict::Survived => survivors(tool, chosen, &mut expected, say),
        Verdict::Broken => return None,
    };
    let unseen = found.seen == 0;
    if unseen || !found.held.is_empty() {
        say(SURVIVED);
    }
    for stale in &expected {
        let (path, mutant, table) = (stale.path, stale.mutant, excused::TABLE);
        say(&format!("{path}: `{mutant}` is excused and was caught: remove it from {table}"));
    }
    let held = |one: &&&Known| {
        let excused = expected.iter().any(|stale| stale.path == one.path);
        unseen || excused || found.held.iter().any(|other| std::ptr::eq(*other, **one))
    };
    let proven: Vec<&Known> = chosen.iter().filter(|one| !held(one)).copied().collect();
    Some(Proved { whole: proven.len() == chosen.len() && expected.is_empty(), proven })
}

fn proven(tool: &Tool<'_>, known: &[Known], chosen: &[&Known], say: &mut dyn FnMut(&str)) -> bool {
    if chosen.is_empty() {
        return true;
    }
    say(&format!("{} functions are mutated", chosen.len()));
    let Some(run) = mutated(tool, chosen, say) else { return false };
    if run.proven.is_empty() {
        return false;
    }
    if run.proven.len() < chosen.len() {
        say(&format!("recorded as proven: {} of {} functions; the others stay owed", run.proven.len(), chosen.len()));
    }
    recorded(&ledger::settle(tool.root, known, &run.proven, Column::Mutants), LEDGER, say) && run.whole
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

fn readable<T>(read: std::io::Result<T>, say: &mut dyn FnMut(&str)) -> Option<T> {
    match read {
        Ok(value) => Some(value),
        Err(error) => {
            say(&format!("{LEDGER} cannot be read: {error}"));
            None
        }
    }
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
    let Some(owed) = readable(ledger::owed(root, &known, Column::Mutants), say) else { return false };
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
    let Some(candidates) = readable(ledger::waiting(tool.root, &known, Column::Mutants), say) else { return false };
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
    let Some(chosen) = readable(debt_chosen(tool.root, known), say) else { return false };
    if chosen.is_empty() {
        return true;
    }
    say(&format!("{} inherited functions are mutated to burn down the debt", chosen.len()));
    match verdict((tool.mutate)(tool.root, &selection(&chosen)), say) {
        Verdict::Caught => recorded(&ledger::settle(tool.root, known, &chosen, Column::Mutants), LEDGER, say),
        Verdict::Survived => {
            say("mutants of inherited functions survived: they stay debt until a test tells them from the original");
            true
        }
        Verdict::Broken => false,
    }
}

pub fn attack(root: &Path, packages: &[&str], say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(root, say).map(|known| within(known, packages)) else { return false };
    if unadopted(root, &known, say) {
        return false;
    }
    let Some(owed) = readable(ledger::owed(root, &known, Column::Attack), say) else { return false };
    for one in owed.iter().take(SHOWN) {
        say(&format!("{} {}", one.package, one.key));
    }
    if !owed.is_empty() {
        let advice = "an agent of another model attacks them through the real entry points, then the reviewer \
                      records it with `cargo xtask attest PACKAGE BY`";
        say(&format!("{} functions changed since they were last attacked: {advice}", owed.len()));
    }
    owed.is_empty()
}

pub fn prove(tool: &Tool<'_>, package: &str, say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(tool.root, say) else { return false };
    if named(&known, package, say).is_empty() {
        return false;
    }
    let Some(debt) = readable(ledger::inherited(tool.root, &known, package, Column::Mutants), say) else {
        return false;
    };
    let chosen: Vec<&Known> = debt.into_iter().filter(|one| host_built(one)).collect();
    proven(tool, &known, &chosen, say)
}

pub fn attest(root: &Path, package: &str, by: &str, say: &mut dyn FnMut(&str)) -> bool {
    let Some(known) = surveyed(root, say) else { return false };
    let all = named(&known, package, say);
    if all.is_empty() || !recorded(&ledger::settle(root, &known, &all, Column::Attack), LEDGER, say) {
        return false;
    }
    let noted = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join(ATTACKS))
        .and_then(|mut log| writeln!(log, "{package}: {} functions, attacked by {by}", all.len()));
    recorded(&noted, ATTACKS, say)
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
        let Some((mutants, attack)) = readable(read, say) else { return false };
        say(&format!("{package}: {mutants} functions never mutated, {attack} never attacked"));
    }
    true
}
