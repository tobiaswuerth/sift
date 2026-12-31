use std::collections::BTreeSet;
use std::iter::once;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
pub use sift_proto::worker::ModelKind;
use sift_store::files::Files;

use crate::formula::{RECIPE_FILE, relative};
use crate::package::Trust;
use crate::published::TOKENIZER_FILE;
use crate::reading::hashed;
use crate::stored::{StoredPackage, kind_word};
use crate::unfit::Unfit;

const HOST: &str = "huggingface.co";
pub const SCHEME: &str = "https://";
const RESOLVE: &str = "/resolve/";
const TREE: &str = "/tree/";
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
pub struct Provided {
    pub name: &'static str,
    pub kind: ModelKind,
    pub hash: &'static str,
    pub repository: &'static str,
    pub revision: &'static str,
    pub licence: &'static str,
    pub files: &'static [FilePin],
}

impl Provided {
    #[must_use]
    pub fn address(&self) -> String {
        format!("{SCHEME}{HOST}/{}{RESOLVE}{}", self.repository, self.revision)
    }

    #[must_use]
    pub fn page(&self) -> String {
        format!("{SCHEME}{HOST}/{}{TREE}{}", self.repository, self.revision)
    }

    #[must_use]
    pub fn publisher(&self) -> &'static str {
        self.repository.split('/').next().unwrap_or(self.repository)
    }

    pub fn words(&self) -> impl Iterator<Item = &'static FilePin> {
        let tokenized = matches!(self.kind, ModelKind::Embedding | ModelKind::Ranking);
        self.files.iter().filter(move |pin| pin.name == RECIPE_FILE || (tokenized && pin.name == TOKENIZER_FILE))
    }

    #[must_use]
    pub fn length(&self) -> u64 {
        self.files.iter().fold(0, |sum, file| file.length.saturating_add(sum))
    }
}

pub fn lookup<'a>(entries: &'a [Provided], name: &str, kind: ModelKind) -> Result<&'a Provided, Unfit> {
    let found = entries.iter().find(|entry| entry.name == name && entry.kind == kind);
    if let Some(entry) = found {
        return Ok(entry);
    }
    let other = entries.iter().find(|entry| entry.name == name);
    let Some(wrong) = other else {
        return Err(Unfit::Unlisted { name: name.to_owned(), kind: kind_word(kind), known: known(entries, kind) });
    };
    Err(Unfit::WrongKind { name: name.to_owned(), wanted: kind_word(kind), found: kind_word(wrong.kind) })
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
    let package = StoredPackage::open(files, folder, Trust::Contents, deadline)?;
    free(entries, name, &package)?;
    let pins = pinned(files, folder, &package, deadline)?;
    let head = header(name, &package);
    Ok(format!("{head}{pins}    ],\n}}\n"))
}

fn free(entries: &[Provided], name: &str, package: &StoredPackage) -> Result<(), Unfit> {
    let listed = lookup(entries, name, package.kind);
    if matches!(&listed, Err(Unfit::WrongKind { .. })) {
        return Err(fault(name, "its name is already provided for another kind"));
    }
    let absent = matches!(&listed, Err(Unfit::Unlisted { .. }));
    let same = matches!(&listed, Ok(known) if known.hash == package.name.to_string());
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
    check_files(name, entry.files)
}

fn check_name(name: &str) -> Result<(), Unfit> {
    check_label(name, "its name", name)
}

fn check_label(name: &str, what: &str, text: &str) -> Result<(), Unfit> {
    if plain(text) {
        return Ok(());
    }
    Err(fault(
        name,
        &format!(
            "{what} is not 1 to {MOST_LABEL} letters, digits, dots, dashes or underscores, one of them a letter or a digit"
        ),
    ))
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
        && text.chars().any(|letter| letter.is_ascii_alphanumeric())
}

fn fault(name: &str, what: &str) -> Unfit {
    Unfit::Entry { name: name.to_owned(), what: what.to_owned() }
}

fn known(entries: &[Provided], kind: ModelKind) -> String {
    let names: Vec<&str> = entries.iter().filter(|entry| entry.kind == kind).map(|entry| entry.name).collect();
    let word = kind_word(kind);
    match names.as_slice() {
        [] => format!("no {word} package is provided yet"),
        [only] => format!("the {word} package is `{only}`"),
        [first @ .., last] => {
            let earlier: Vec<String> = first.iter().map(|name| format!("`{name}`")).collect();
            format!("the {word} packages are {} and `{last}`", earlier.join(", "))
        }
    }
}

fn header(name: &str, package: &StoredPackage) -> String {
    let StoredPackage { kind, name: hash, .. } = package;
    format!(
        "Provided {{\n    name: \"{name}\",\n    kind: ModelKind::{kind:?},\n    hash: \"{hash}\",\n    \
         repository: \"{PLACEHOLDER_REPOSITORY}\",\n    revision: \"{PLACEHOLDER_REVISION}\",\n    \
         licence: \"{PLACEHOLDER_LICENCE}\",\n    files: &[\n"
    )
}

fn pinned(files: &dyn Files, folder: &Path, package: &StoredPackage, deadline: Deadline) -> Result<String, Unfit> {
    let mut shown = String::new();
    for file in once(RECIPE_FILE).chain(package.files.iter().map(String::as_str)) {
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
