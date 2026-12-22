use std::collections::BTreeSet;
use std::iter::once;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::formula::{Purpose, RECIPE_FILE, relative};
use crate::package::{Package, Trust, listed};
use crate::reading::hashed;
use crate::unfit::Unfit;

const HOST: &str = "huggingface.co";
const SCHEME: &str = "https://";
const RESOLVE: &str = "/resolve/";
const HASH_DIGITS: usize = 64;
const REVISION_DIGITS: usize = 40;
const MOST_LABEL: usize = 128;
const PLACEHOLDER_REPOSITORY: &str = "ORGANISATION/NAME";
const PLACEHOLDER_REVISION: &str = "REVISION";
const PLACEHOLDER_LICENCE: &str = "LICENCE";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilePin {
    pub name: &'static str,
    pub length: u64,
    pub hash: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnginePin {
    pub tied: &'static str,
    pub file: &'static str,
    pub length: u64,
    pub hash: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provided {
    pub name: &'static str,
    pub kind: Purpose,
    pub hash: &'static str,
    pub repository: &'static str,
    pub revision: &'static str,
    pub licence: &'static str,
    pub files: &'static [FilePin],
    pub engines: &'static [EnginePin],
}

pub const PROVIDED: &[Provided] = &[];

impl Provided {
    #[must_use]
    pub fn address(&self) -> String {
        format!("{SCHEME}{HOST}/{}{RESOLVE}{}", self.repository, self.revision)
    }
}

pub fn lookup<'a>(entries: &'a [Provided], name: &str, kind: Purpose) -> Result<&'a Provided, Unfit> {
    let found = entries.iter().find(|entry| entry.name == name && entry.kind == kind);
    if let Some(entry) = found {
        return Ok(entry);
    }
    let other = entries.iter().find(|entry| entry.name == name);
    let Some(wrong) = other else {
        return Err(Unfit::Unlisted { name: name.to_owned(), kind: kind_name(kind), known: known(entries, kind) });
    };
    Err(Unfit::WrongKind { name: name.to_owned(), wanted: kind_name(kind), found: kind_name(wrong.kind) })
}

pub fn check(entries: &[Provided]) -> Result<(), Unfit> {
    let mut names = BTreeSet::new();
    for entry in entries {
        check_entry(entry)?;
        if !names.insert(entry.name) {
            return Err(fault(entry.name, "its name appears twice in the table"));
        }
    }
    Ok(())
}

pub fn entry(
    entries: &[Provided],
    files: &dyn Files,
    folder: &Path,
    name: &str,
    deadline: Deadline,
) -> Result<String, Unfit> {
    check_name(name)?;
    let package = Package::open(files, folder, Trust::Contents, deadline)?;
    free(entries, name, package.formula().kind, package.name())?;
    let pins = pinned(files, folder, &package, deadline)?;
    let head = header(name, &package, package.name());
    Ok(format!("{head}{pins}    ],\n    engines: &[],\n}}\n"))
}

fn free(entries: &[Provided], name: &str, kind: Purpose, hash: ContentHash) -> Result<(), Unfit> {
    let listed = lookup(entries, name, kind);
    if matches!(&listed, Err(Unfit::WrongKind { .. })) {
        return Err(fault(name, "its name is already provided for another kind"));
    }
    let absent = matches!(&listed, Err(Unfit::Unlisted { .. }));
    let same = matches!(&listed, Ok(known) if known.hash == hash.to_string());
    if absent || same {
        return Ok(());
    }
    Err(fault(name, "its name is already provided for other bytes"))
}

fn check_entry(entry: &Provided) -> Result<(), Unfit> {
    let name = entry.name;
    check_name(name)?;
    check_hash(name, "the package", entry.hash)?;
    check_repository(name, entry.repository)?;
    check_revision(name, entry.revision)?;
    check_label(name, "its licence", entry.licence)?;
    check_files(name, entry.files)?;
    check_engines(name, entry.engines)
}

fn check_name(name: &str) -> Result<(), Unfit> {
    check_label(name, "its name", name)
}

fn check_label(name: &str, what: &str, text: &str) -> Result<(), Unfit> {
    if plain(text) {
        return Ok(());
    }
    Err(fault(name, &format!("{what} is not 1 to {MOST_LABEL} letters, digits, dots, dashes or underscores")))
}

fn check_hash(name: &str, what: &str, hash: &str) -> Result<(), Unfit> {
    if ContentHash::parsed(hash).is_some() {
        return Ok(());
    }
    Err(fault(name, &format!("the hash of {what} is not {HASH_DIGITS} hex digits")))
}

fn check_repository(name: &str, repository: &str) -> Result<(), Unfit> {
    let segments = repository.split_once('/').is_some_and(|(owner, model)| plain(owner) && plain(model));
    if segments {
        return Ok(());
    }
    Err(fault(name, "its repository is not two plain names around one slash"))
}

fn check_revision(name: &str, revision: &str) -> Result<(), Unfit> {
    let digits =
        revision.len() == REVISION_DIGITS && revision.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if digits {
        return Ok(());
    }
    Err(fault(name, &format!("its revision is not {REVISION_DIGITS} lowercase hex digits")))
}

fn check_files(name: &str, files: &[FilePin]) -> Result<(), Unfit> {
    if files.is_empty() {
        return Err(fault(name, "it lists no files"));
    }
    let mut seen = BTreeSet::new();
    for pin in files {
        check_pin(name, pin.name, pin.length, pin.hash)?;
        if !seen.insert(pin.name) {
            return Err(fault(name, &format!("it lists the file `{}` twice", pin.name)));
        }
    }
    Ok(())
}

fn check_engines(name: &str, engines: &[EnginePin]) -> Result<(), Unfit> {
    let mut seen = BTreeSet::new();
    for engine in engines {
        check_label(name, "what an engine is tied to", engine.tied)?;
        check_pin(name, engine.file, engine.length, engine.hash)?;
        if !seen.insert(engine.file) {
            return Err(fault(name, &format!("it lists the engine file `{}` twice", engine.file)));
        }
    }
    Ok(())
}

fn check_pin(name: &str, file: &str, length: u64, hash: &str) -> Result<(), Unfit> {
    if !relative(file) {
        return Err(fault(name, &format!("its file `{file}` is not a relative path inside the package")));
    }
    if length == 0 {
        return Err(fault(name, &format!("its file `{file}` has a length of 0")));
    }
    check_hash(name, &format!("the file `{file}`"), hash)
}

fn plain(text: &str) -> bool {
    (1..=MOST_LABEL).contains(&text.len())
        && text.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '.'))
}

fn fault(name: &str, what: &str) -> Unfit {
    Unfit::Entry { name: name.to_owned(), what: what.to_owned() }
}

fn known(entries: &[Provided], kind: Purpose) -> String {
    let names: Vec<&str> = entries.iter().filter(|entry| entry.kind == kind).map(|entry| entry.name).collect();
    let word = kind_name(kind);
    match names.as_slice() {
        [] => format!("no {word} package is provided yet"),
        [only] => format!("the {word} package is `{only}`"),
        [first @ .., last] => {
            let earlier: Vec<String> = first.iter().map(|name| format!("`{name}`")).collect();
            format!("the {word} packages are {} and `{last}`", earlier.join(", "))
        }
    }
}

const fn kind_name(kind: Purpose) -> &'static str {
    match kind {
        Purpose::Embedding => "embedding",
        Purpose::Ranking => "ranking",
    }
}

const fn kind_variant(kind: Purpose) -> &'static str {
    match kind {
        Purpose::Embedding => "Purpose::Embedding",
        Purpose::Ranking => "Purpose::Ranking",
    }
}

fn header(name: &str, package: &Package, hash: ContentHash) -> String {
    format!(
        "Provided {{\n    name: \"{name}\",\n    kind: {},\n    hash: \"{hash}\",\n    \
         repository: \"{PLACEHOLDER_REPOSITORY}\",\n    revision: \"{PLACEHOLDER_REVISION}\",\n    \
         licence: \"{PLACEHOLDER_LICENCE}\",\n    files: &[\n",
        kind_variant(package.formula().kind)
    )
}

fn pinned(files: &dyn Files, folder: &Path, package: &Package, deadline: Deadline) -> Result<String, Unfit> {
    let mut shown = String::new();
    for file in once(RECIPE_FILE).chain(listed(package.formula())) {
        let path = folder.join(file);
        let length = files.length(&path)?;
        let hash = hashed(files, &path, deadline)?;
        shown.push_str(&line(file, length, hash));
    }
    Ok(shown)
}

fn line(file: &str, length: u64, hash: ContentHash) -> String {
    format!("        FilePin {{ name: \"{file}\", length: {length}, hash: \"{hash}\" }},\n")
}
