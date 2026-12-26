use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::children::{self, BUILD_FOLDER};
use crate::ledger::Known;
use crate::programs::{self, Handed};
use crate::turns;
use crate::waits::{ANSWER, DAY, answered, ended};

const JOBS: &str = "4";
const LONGEST_RUN: &str = "60";
const REPORT: &str = "target/mutants.out";
const OUTCOMES: &str = "outcomes.json";
const LISTING: &[&str] = &["mutants", "--list", "--colors", "never"];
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

pub struct Selection {
    pub files: Vec<String>,
    pub pattern: String,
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
pub fn selection(found: &[Mutation<'_>]) -> Selection {
    let mut rows: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for one in found {
        rows.entry(one.path).or_default().insert(one.row);
    }
    let mut places = Vec::new();
    for (path, held) in &rows {
        let numbers: Vec<String> = held.iter().map(ToString::to_string).collect();
        places.push(format!("{}:(?:{})", path.replace('.', r"\."), numbers.join("|")));
    }
    Selection { files: rows.into_keys().map(str::to_owned).collect(), pattern: format!("^(?:{}):", places.join("|")) }
}

fn filed(files: &[String]) -> impl Iterator<Item = &str> {
    files.iter().flat_map(|file| ["--file", file.as_str()])
}

#[must_use]
pub fn arguments(selection: &Selection) -> Vec<&str> {
    SETTINGS.iter().copied().chain(filed(&selection.files)).chain(["--re", selection.pattern.as_str()]).collect()
}

pub fn listing(root: &Path, files: &[String]) -> io::Result<String> {
    let output = answered(children::program("cargo").current_dir(root).args(LISTING).args(filed(files)), ANSWER)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim()))
}

pub fn mutating(root: &Path, selection: &Selection, handed: &[Handed]) -> io::Result<Command> {
    let mut command = children::program("cargo");
    command.current_dir(root).env_remove(BUILD_FOLDER).args(arguments(selection));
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

pub fn fates(root: &Path) -> io::Result<BTreeMap<String, Fate>> {
    let report = root.join(REPORT);
    let read: Value = serde_json::from_str(&fs::read_to_string(report.join(OUTCOMES))?)?;
    let mut found = BTreeMap::new();
    for outcome in read.get("outcomes").and_then(Value::as_array).into_iter().flatten() {
        let said = |place: &str| outcome.pointer(place).and_then(Value::as_str).unwrap_or_default();
        let fate = match said("/summary") {
            "CaughtMutant" => Fate::Caught,
            "MissedMutant" | "Timeout" => Fate::Survived,
            "Unviable" if refused(&String::from_utf8_lossy(&fs::read(report.join(said("/log_path")))?)) => {
                Fate::Refused
            }
            "Unviable" => Fate::Unbuilt,
            _ => continue,
        };
        found.insert(said("/scenario/Mutant/name").to_owned(), fate);
    }
    Ok(found)
}
