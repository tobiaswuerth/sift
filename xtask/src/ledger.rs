use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::seal::hashed;
use crate::syntax::{Parsed, functions};

const LEDGERS: &str = "proof/ledger";
const UNPROVEN: &[&str] = &["crates/testkit/"];
const NEVER: &str = "-";

pub struct Known {
    pub package: String,
    pub path: String,
    pub name: String,
    pub key: String,
    pub hash: String,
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
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let proven =
        |tree: &&Parsed<'_>| !tree.source.test() && !UNPROVEN.iter().any(|prefix| tree.source.path.starts_with(prefix));
    for tree in parsed.iter().filter(proven) {
        let package = tree.source.package();
        for function in functions(tree) {
            let Some(lines) = function.whole() else { continue };
            let text: String = tree.source.lines.get(lines).unwrap_or_default().concat();
            let dense: String = text.chars().filter(|letter| !letter.is_whitespace()).collect();
            let inner = function.path.strip_prefix(&package).unwrap_or(function.path).trim_start_matches('/');
            let plain = format!("{inner} {}", function.titled());
            let count = seen.entry(format!("{package} {plain}")).or_default();
            *count = usize::saturating_add(*count, 1);
            let key = if *count > 1 { format!("{plain}#{count}") } else { plain };
            let hash = format!("{:016x}", hashed(dense.as_bytes()));
            found.push(Known {
                package: package.clone(),
                path: function.path.to_owned(),
                name: function.name(),
                key,
                hash,
            });
        }
    }
    found
}

fn file(root: &Path, package: &str) -> PathBuf {
    root.join(LEDGERS).join(format!("{}.txt", package.rsplit('/').next().unwrap_or(package)))
}

#[must_use]
pub fn adopted(root: &Path, package: &str) -> bool {
    file(root, package).is_file()
}

#[must_use]
pub fn read(root: &Path, package: &str) -> Rows {
    let text = fs::read_to_string(file(root, package)).unwrap_or_default();
    let mut rows = Rows::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, ' ');
        if let (Some(mutants), Some(attack), Some(key)) = (parts.next(), parts.next(), parts.next()) {
            rows.insert(key.to_owned(), Row { mutants: mutants.to_owned(), attack: attack.to_owned() });
        }
    }
    rows
}

fn write(root: &Path, package: &str, rows: &Rows) -> io::Result<()> {
    let path = file(root, package);
    fs::create_dir_all(path.parent().unwrap_or(root))?;
    let lines: Vec<String> = rows.iter().map(|(key, row)| format!("{} {} {key}\n", row.mutants, row.attack)).collect();
    fs::write(path, lines.concat())
}

#[must_use]
pub fn packages(known: &[Known]) -> BTreeSet<&str> {
    known.iter().map(|one| one.package.as_str()).collect()
}

#[must_use]
pub fn owed<'a>(root: &Path, known: &'a [Known], column: Column) -> Vec<&'a Known> {
    let mut found = Vec::new();
    for package in packages(known) {
        let rows = read(root, package);
        let settled =
            |one: &&Known| rows.get(&one.key).is_some_and(|row| row.mark(column).trim_start_matches('~') == one.hash);
        found.extend(known.iter().filter(|one| one.package == package).filter(|one| !settled(one)));
    }
    found
}

#[must_use]
pub fn inherited<'a>(root: &Path, known: &'a [Known], package: &str, column: Column) -> Vec<&'a Known> {
    let rows = read(root, package);
    let debt = |one: &&Known| rows.get(&one.key).is_some_and(|row| row.mark(column) == format!("~{}", one.hash));
    known.iter().filter(|one| one.package == package).filter(debt).collect()
}

pub fn settle(root: &Path, known: &[Known], proven: &[&Known], column: Column) -> io::Result<()> {
    for package in packages(known) {
        let mut rows = read(root, package);
        let live: BTreeSet<&str> =
            known.iter().filter(|known| known.package == package).map(|known| known.key.as_str()).collect();
        rows.retain(|key, _| live.contains(key.as_str()));
        for one in proven.iter().filter(|one| one.package == package) {
            let fresh = Row { mutants: NEVER.to_owned(), attack: NEVER.to_owned() };
            rows.entry(one.key.clone()).or_insert(fresh).set(column, one.hash.clone());
        }
        if adopted(root, package) || proven.iter().any(|one| one.package == package) {
            write(root, package, &rows)?;
        }
    }
    Ok(())
}

pub fn adopt(root: &Path, known: &[Known], package: &str) -> io::Result<usize> {
    let mut rows = read(root, package);
    let before = rows.len();
    for one in known.iter().filter(|known| known.package == package) {
        let mark = format!("~{}", one.hash);
        rows.entry(one.key.clone()).or_insert_with(|| Row { mutants: mark.clone(), attack: mark });
    }
    write(root, package, &rows)?;
    Ok(rows.len().saturating_sub(before))
}
