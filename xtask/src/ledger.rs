use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::files::git;
use crate::seal::hashed;
use crate::syntax::{Parsed, Platform, keyed};

const LEDGERS: &str = "proof/ledger";
pub const ATTACKS: &str = "proof/attacks.txt";
pub const UNPROVEN: &[&str] = &["crates/testkit"];
const RESTORE: &str = ": restore the file from git";
const NEVER: &str = "-";

#[derive(PartialEq, Eq)]
pub struct Known {
    pub package: String,
    pub path: String,
    pub name: String,
    pub key: String,
    pub hash: String,
    pub platform: Platform,
    pub lines: Range<usize>,
}

#[derive(Clone)]
pub struct Row {
    pub mutants: String,
    pub attack: String,
}

#[derive(Clone, Copy)]
pub enum Column {
    Mutants,
    Attack,
}

impl Row {
    #[must_use]
    pub fn proven(&self) -> bool {
        self.mutants != NEVER && !self.mutants.starts_with('~')
    }

    fn settles(&self, column: Column, hash: &str) -> bool {
        let mark = self.mark(column);
        mark.strip_prefix('~').unwrap_or(mark) == hash
    }

    fn mark(&self, column: Column) -> &str {
        match column {
            Column::Mutants => &self.mutants,
            Column::Attack => &self.attack,
        }
    }

    fn set(&mut self, column: Column, mark: String) {
        match column {
            Column::Mutants => self.mutants = mark,
            Column::Attack => self.attack = mark,
        }
    }
}

pub type Rows = BTreeMap<String, Row>;

#[must_use]
pub fn known(parsed: &[Parsed<'_>]) -> Vec<Known> {
    let mut found = Vec::new();
    let proven = |tree: &&Parsed<'_>| !tree.source.test() && !UNPROVEN.contains(&tree.source.package().as_str());
    for tree in parsed.iter().filter(proven) {
        let package = tree.source.package();
        for keyed in keyed(tree, " ") {
            let hash = hashed(keyed.text.as_bytes());
            found.push(Known {
                package: package.clone(),
                path: keyed.function.path.to_owned(),
                name: keyed.function.name(),
                key: keyed.key,
                hash,
                platform: keyed.function.platform(),
                lines: keyed.function.lines().unwrap_or(0..0),
            });
        }
    }
    found
}

#[must_use]
pub fn place(package: &str) -> String {
    format!("{LEDGERS}/{}.txt", package.rsplit('/').next().unwrap_or(package))
}

fn file(root: &Path, package: &str) -> PathBuf {
    root.join(place(package))
}

#[must_use]
pub fn adopted(root: &Path, package: &str) -> bool {
    file(root, package).is_file()
}

fn attacked(root: &Path, package: &str) -> io::Result<bool> {
    let log = root.join(ATTACKS);
    if !log.is_file() {
        return Ok(false);
    }
    let logged =
        fs::read_to_string(log).map_err(|error| io::Error::new(error.kind(), format!("{ATTACKS}: {error}")))?;
    let own = format!("{package}: ");
    Ok(logged.lines().any(|line| line.starts_with(&own)))
}

pub fn lost(root: &Path, package: &str) -> io::Result<bool> {
    if adopted(root, package) {
        return Ok(false);
    }
    let place = place(package);
    let held = git(root, &["log", "--all", "--full-history", "--max-count=1", "--format=%H", "--", &place])?;
    Ok(!held.is_empty() || attacked(root, package)?)
}

pub fn read(root: &Path, package: &str) -> io::Result<Rows> {
    let place = place(package);
    let text = match fs::read_to_string(root.join(&place)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Rows::new()),
        Err(error) => {
            let advice = if error.kind() == io::ErrorKind::InvalidData { RESTORE } else { "" };
            return Err(io::Error::new(error.kind(), format!("{place}: {error}{advice}")));
        }
    };
    let mut rows = Rows::new();
    for (number, line) in (1_usize..).zip(text.lines()) {
        let mut parts = line.splitn(3, ' ');
        let (Some(mutants), Some(attack), Some(key)) = (parts.next(), parts.next(), parts.next()) else {
            let said = format!("{place}:{number} holds no mutation mark, attack mark and function{RESTORE}");
            return Err(io::Error::new(io::ErrorKind::InvalidData, said));
        };
        rows.insert(key.to_owned(), Row { mutants: mutants.to_owned(), attack: attack.to_owned() });
    }
    Ok(rows)
}

fn write(root: &Path, package: &str, rows: &Rows) -> io::Result<()> {
    let lines: Vec<String> = rows.iter().map(|(key, row)| format!("{} {} {key}\n", row.mutants, row.attack)).collect();
    crate::files::replace(&file(root, package), lines.concat().as_bytes())
}

#[must_use]
pub fn packages(known: &[Known]) -> BTreeSet<&str> {
    known.iter().map(|one| one.package.as_str()).collect()
}

pub fn owed<'a>(root: &Path, known: &'a [Known], column: Column) -> io::Result<Vec<&'a Known>> {
    let mut found = Vec::new();
    for package in packages(known) {
        let rows = read(root, package)?;
        let settled = |one: &&Known| rows.get(&one.key).is_some_and(|row| row.settles(column, &one.hash));
        found.extend(known.iter().filter(|one| one.package == package).filter(|one| !settled(one)));
    }
    Ok(found)
}

pub fn inherited<'a>(root: &Path, known: &'a [Known], package: &str, column: Column) -> io::Result<Vec<&'a Known>> {
    let rows = read(root, package)?;
    let debt = |one: &&Known| rows.get(&one.key).is_some_and(|row| row.mark(column) == format!("~{}", one.hash));
    Ok(known.iter().filter(|one| one.package == package).filter(debt).collect())
}

pub fn waiting<'a>(root: &Path, known: &'a [Known], column: Column) -> io::Result<Vec<&'a Known>> {
    let mut found = owed(root, known, column)?;
    for package in packages(known) {
        found.extend(inherited(root, known, package, column)?);
    }
    Ok(found)
}

pub fn settle(root: &Path, live: &[Known], proven: &[&Known], column: Column) -> io::Result<()> {
    let surveyed = packages(live);
    let touched: BTreeSet<&str> =
        surveyed.iter().copied().chain(proven.iter().map(|one| one.package.as_str())).collect();
    for package in touched {
        let mut rows = read(root, package)?;
        for one in proven.iter().filter(|one| one.package == package) {
            let fresh = Row { mutants: NEVER.to_owned(), attack: NEVER.to_owned() };
            rows.entry(one.key.clone()).or_insert(fresh).set(column, one.hash.clone());
        }
        let kept: BTreeSet<&str> =
            live.iter().filter(|one| one.package == package).map(|one| one.key.as_str()).collect();
        rows.retain(|key, _| !surveyed.contains(package) || kept.contains(key.as_str()));
        if adopted(root, package) || proven.iter().any(|one| one.package == package) {
            write(root, package, &rows)?;
        }
    }
    Ok(())
}

pub const ADOPTED: &str = "has a ledger already: a function that is new or changed since it was adopted owes its proof";

pub fn adopt(root: &Path, known: &[Known], package: &str) -> io::Result<usize> {
    if adopted(root, package) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{package} {ADOPTED}")));
    }
    let mut rows = Rows::new();
    for one in known.iter().filter(|known| known.package == package) {
        let mark = format!("~{}", one.hash);
        rows.insert(one.key.clone(), Row { mutants: mark.clone(), attack: mark });
    }
    write(root, package, &rows)?;
    Ok(rows.len())
}
