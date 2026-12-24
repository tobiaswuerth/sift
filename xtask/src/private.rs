use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::files::{present, private_list};
use crate::machines::traces;

pub const PUBLIC: &[&str] = &["LICENSE", "crates/model/src/provided.rs"];
pub const MISSING: &str = "the git folder's info/private names no private words: write one per line there (names, \
                           addresses, folders of this machine); it is never tracked";
pub const LISTED: &str = "of the git folder's info/private: remove it";
pub const UNVERSIONED: &str = "the private-word check needs a git repository";

#[derive(Debug)]
pub enum Unlisted {
    Unversioned { error: io::Error },
    Unreadable { list: PathBuf, error: io::Error },
    Missing,
}

impl fmt::Display for Unlisted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unversioned { error } => write!(formatter, "{UNVERSIONED}: {error}"),
            Self::Unreadable { list, error } => write!(formatter, "{} cannot be read: {error}", list.display()),
            Self::Missing => formatter.write_str(MISSING),
        }
    }
}

pub fn listed_words(root: &Path) -> Result<Vec<String>, Unlisted> {
    let list = private_list(root).map_err(|error| Unlisted::Unversioned { error })?;
    let text = match fs::read_to_string(&list) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Unlisted::Unreadable { list, error }),
    };
    let words: Vec<String> =
        text.lines().map(|line| line.trim().to_lowercase()).filter(|line| !line.is_empty()).collect();
    if words.is_empty() { Err(Unlisted::Missing) } else { Ok(words) }
}

struct Gathered {
    words: Vec<String>,
    listed: Vec<String>,
}

fn gathered(root: &Path) -> Result<Gathered, Unlisted> {
    let words = listed_words(root)?;
    let listed = present(root).map_err(|error| Unlisted::Unversioned { error })?;
    Ok(Gathered { words, listed })
}

#[must_use]
pub fn spared(path: &str) -> bool {
    PUBLIC.contains(&path)
}

#[must_use]
pub fn held(text: &str, words: &[String]) -> Vec<usize> {
    let lowered = text.to_lowercase();
    (1_usize..).zip(words).filter(|(_, word)| lowered.contains(word.as_str())).map(|(number, _)| number).collect()
}

#[must_use]
pub fn name_faults(path: &str, words: &[String]) -> Vec<String> {
    held(path, words)
        .into_iter()
        .map(|number| format!("{path}: its name holds private word {number} {LISTED}"))
        .collect()
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let Gathered { words, listed } = match gathered(root) {
        Ok(found) => found,
        Err(unlisted) => return vec![unlisted.to_string()],
    };
    let mut found = Vec::new();
    for path in listed.iter().filter(|path| !spared(path)) {
        found.extend(name_faults(path, &words));
        if !root.join(path).is_file() {
            continue;
        }
        match fs::read(root.join(path)) {
            Ok(bytes) => {
                let numbers = held(&String::from_utf8_lossy(&bytes), &words);
                found.extend(numbers.into_iter().map(|number| format!("{path} holds private word {number} {LISTED}")));
                found.extend(traces(path, &bytes));
            }
            Err(error) => found.push(format!("{path} cannot be read: {error}")),
        }
    }
    found
}

#[must_use]
pub fn message_faults(root: &Path, message: &str) -> Vec<String> {
    match listed_words(root) {
        Ok(words) => held(message, &words)
            .into_iter()
            .map(|number| format!("the commit message holds private word {number} {LISTED}"))
            .collect(),
        Err(unlisted) => vec![unlisted.to_string()],
    }
}
