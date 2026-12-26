use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::available_parallelism;

use serde_json::Value;

use crate::children::{self, BUILD_FOLDER};
use crate::ledger::Known;
use crate::programs::{self, Handed};
use crate::seal::hashed;
use crate::states::there;
use crate::turns;
use crate::waits::{ANSWER, DAY, answered, ended};

const JOBS: usize = 4;
const ONE_JOB: usize = 1;
const THREADS: &str = "NEXTEST_TEST_THREADS";
const PROFILE: &str = "NEXTEST_PROFILE";
const FIRST_FAILURE: &str = "mutants";
const SUMMARIES: &[&str] = &["tests run:", "test run:"];
const OUT_OF_TIME: &str = "timed out";
const FAILED: &str = " failed";
const UNSTARTED: &str = "exec failed";
const LEAKED: &str = " due to being leaky)";
const TERMINAL_COLOURS: &str = "CARGO_TERM_COLOR";
const COLOURLESS: &str = "never";
const LONGEST_RUN: &str = "60";
const REPORT: &str = "target/mutants.out";
const OUTCOMES: &str = "outcomes.json";
const COPIES: &str = "sift-mutants";
const CHECKOUT_LETTERS: usize = 8;
const TEMPORARY_FOLDER: &[&str] = if cfg!(windows) { &["TMP", "TEMP"] } else { &["TMPDIR"] };
const LISTING: &[&str] = &["mutants", "--list", "--colors", "never"];
const SETTINGS: &[&str] = &[
    "mutants",
    "--no-shuffle",
    "--test-tool",
    "nextest",
    "--output",
    "target",
    "--cap-lints",
    "true",
    "--gitignore",
    "true",
    "--minimum-test-timeout",
    LONGEST_RUN,
];

pub struct Selection {
    pub files: Vec<String>,
    pub pattern: String,
    pub alone: bool,
}

pub struct Mutation<'a> {
    line: &'a str,
    change: &'a str,
    path: &'a str,
    row: usize,
    column: usize,
    held: Vec<&'a Known>,
}

impl<'a> Mutation<'a> {
    fn read(line: &'a str, chosen: &[&'a Known]) -> Option<Self> {
        let (place, change) = line.split_once(": ")?;
        let mut parts = place.rsplitn(3, ':');
        let column = parts.next()?.parse().ok()?;
        let row: usize = parts.next()?.parse().ok()?;
        let path = parts.next().filter(|path| chosen.iter().any(|one| one.path == *path))?;
        let index = row.saturating_sub(1);
        let held = chosen.iter().copied().filter(|one| one.path == path && one.lines.contains(&index)).collect();
        Some(Self { line, change, path, row, column, held })
    }

    #[must_use]
    pub const fn line(&self) -> &'a str {
        self.line
    }

    #[must_use]
    pub const fn change(&self) -> &'a str {
        self.change
    }

    #[must_use]
    pub fn within(&self, one: &Known) -> bool {
        self.held.iter().any(|held| std::ptr::eq(*held, one))
    }
}

pub fn gathered<'a>(chosen: &[&'a Known], listing: &'a str) -> io::Result<Vec<Mutation<'a>>> {
    let mut found = Vec::new();
    for line in listing.lines() {
        let Some(mutation) = Mutation::read(line, chosen) else {
            return Err(io::Error::other(format!("`{line}` names no place in the chosen files")));
        };
        if !mutation.held.is_empty() {
            found.push(mutation);
        }
    }
    found.sort_by_key(|one| (one.path, one.row, one.column));
    Ok(found)
}

#[must_use]
pub fn selection<'m, 'a: 'm>(found: impl IntoIterator<Item = &'m Mutation<'a>>) -> Selection {
    let mut rows: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for one in found {
        rows.entry(one.path).or_default().insert(one.row);
    }
    let mut places = Vec::new();
    for (path, held) in &rows {
        let numbers: Vec<String> = held.iter().map(ToString::to_string).collect();
        places.push(format!("{}:(?:{})", path.replace('.', r"\."), numbers.join("|")));
    }
    let files = rows.into_keys().map(str::to_owned).collect();
    Selection { files, pattern: format!("^(?:{}):", places.join("|")), alone: false }
}

fn filed(files: &[String]) -> impl Iterator<Item = &str> {
    files.iter().flat_map(|file| ["--file", file.as_str()])
}

#[must_use]
pub fn arguments(selection: &Selection) -> Vec<String> {
    let jobs = if selection.alone { ONE_JOB } else { JOBS }.to_string();
    let chosen = filed(&selection.files).chain(["--re", selection.pattern.as_str(), "--jobs", jobs.as_str()]);
    SETTINGS.iter().copied().chain(chosen).map(str::to_owned).collect()
}

pub fn listing(root: &Path, files: &[String]) -> io::Result<String> {
    let output = answered(children::program("cargo").current_dir(root).args(LISTING).args(filed(files)), ANSWER)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim()))
}

fn copies(root: &Path) -> PathBuf {
    let checkout: String = hashed(root.as_os_str().as_encoded_bytes()).chars().take(CHECKOUT_LETTERS).collect();
    std::env::temp_dir().join(format!("{COPIES}-{checkout}"))
}

pub fn clear_copies(root: &Path) -> io::Result<()> {
    let place = copies(root);
    let gone = there(fs::remove_dir_all(&place)).map(|_gone| ());
    gone.map_err(|error| io::Error::new(error.kind(), format!("{} could not be cleared: {error}", place.display())))
}

pub fn make_room(root: &Path) -> io::Result<()> {
    clear_copies(root)?;
    fs::create_dir_all(copies(root))
}

pub fn mutating(root: &Path, selection: &Selection, handed: &[Handed]) -> io::Result<Command> {
    let mut command = children::program("cargo");
    command.current_dir(root).env_remove(BUILD_FOLDER).args(arguments(selection)).env(PROFILE, FIRST_FAILURE);
    command.env(TERMINAL_COLOURS, COLOURLESS).envs(TEMPORARY_FOLDER.iter().map(|name| (name, copies(root))));
    if !selection.alone {
        command.env(THREADS, available_parallelism()?.get().div_ceil(JOBS).to_string());
    }
    for program in handed {
        command.env(program.name, &program.path);
    }
    turns::lent(root, &mut command)?;
    Ok(command)
}

pub fn cargo_mutants(root: &Path, selection: &Selection) -> io::Result<i32> {
    mutate(root, std::env::var_os(BUILD_FOLDER).as_deref(), selection)
}

pub fn mutate(root: &Path, target: Option<&OsStr>, selection: &Selection) -> io::Result<i32> {
    let handed = programs::handed(root, target)?;
    let status = ended(&mut mutating(root, selection, &handed)?, DAY)?;
    Ok(status.code().ok_or(io::ErrorKind::Interrupted)?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Caught,
    Lagged,
    Unstarted,
    Survived,
    Refused,
    Unbuilt,
    Untried,
}

fn refused(log: &str) -> bool {
    let mut faulty = false;
    for line in log.lines() {
        faulty = line.starts_with("error") || (faulty && !line.starts_with("warning"));
        if faulty && line.trim_start().starts_with("--> ") {
            return true;
        }
    }
    false
}

fn failed(counted: &str) -> bool {
    let Some((count, rest)) = counted.split_once(FAILED) else { return false };
    count.chars().all(|digit| digit.is_ascii_digit()) && rest != format!(" ({count}{LEAKED}")
}

fn verdict(log: &str) -> Fate {
    let sums = |line: &&str| SUMMARIES.iter().any(|summary| line.contains(summary));
    let summary = log.lines().rfind(sums).unwrap_or_default();
    if summary.split([',', ':']).any(|counted| failed(counted.trim())) {
        Fate::Caught
    } else if !summary.contains(UNSTARTED) && [OUT_OF_TIME, LEAKED].iter().any(|sign| summary.contains(sign)) {
        Fate::Lagged
    } else {
        Fate::Unstarted
    }
}

pub fn fates(root: &Path) -> io::Result<BTreeMap<String, Fate>> {
    let report = root.join(REPORT);
    let read: Value = serde_json::from_str(&fs::read_to_string(report.join(OUTCOMES))?)?;
    let mut found = BTreeMap::new();
    for outcome in read.get("outcomes").and_then(Value::as_array).into_iter().flatten() {
        let said = |place: &str| outcome.pointer(place).and_then(Value::as_str).unwrap_or_default();
        let log = || fs::read(report.join(said("/log_path"))).map(|log| String::from_utf8_lossy(&log).into_owned());
        let fate = match said("/summary") {
            "CaughtMutant" => verdict(&log()?),
            "MissedMutant" | "Timeout" => Fate::Survived,
            "Unviable" if refused(&log()?) => Fate::Refused,
            "Unviable" => Fate::Unbuilt,
            _ => continue,
        };
        found.insert(said("/scenario/Mutant/name").to_owned(), fate);
    }
    Ok(found)
}
