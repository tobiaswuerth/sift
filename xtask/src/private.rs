use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::children;
use crate::files::{entries, own_folder, present, private_list};
use crate::machines::{traced, traces};
use crate::notes::lapse;
use crate::seal::hashed;
use crate::texts::{folded, readings, wide_marked};
use crate::turns::Wall;
use crate::waits::{ANSWER, ended, fault};

pub struct Spared {
    pub file: &'static str,
    pub word: &'static str,
}

pub const IDENTITY: &str = "the name or address of who made it";
pub const PUBLIC: &[Spared] = &[
    Spared { file: "LICENSE", word: "91a524a2760a84841a82a907b084d1f1" },
    Spared { file: "crates/model/src/provided.rs", word: "47f18dc619e4a1ae8e63c2926a6e7dd5" },
];
pub const MAKERS: &[Spared] = &[Spared { file: IDENTITY, word: "47f18dc619e4a1ae8e63c2926a6e7dd5" }];
pub const MISSING: &str = "the git folder's info/private names no private words: write one per line there (names, \
                           addresses, folders of this machine); it is never tracked";
pub const SPOILED_LIST: &str = "the git folder's info/private holds a control character, as a file does that a power cut \
                           spoiled: write its words anew, one per line";
const BYTE_ORDER_MARK: char = '\u{feff}';
const PARTING: &[char] = &['\n', '\r', '\t'];
pub const LISTED: &str = "of the git folder's info/private: remove it";
pub const SCANNER: &str = "gitleaks";
pub const SECRET: &str = "the commit message holds a secret: write it without";
pub const MACHINE_NAMED: &str = "names a folder of a machine: write it without a drive or a home";
pub const UNVERSIONED: &str = "the private-word check needs a git repository";
pub const WIDE: &str =
    "begins with the byte-order mark of UTF-16 or UTF-32, which the scan for secrets cannot read: save it as UTF-8";
pub const UNWRITTEN: &str = "cannot be written, so the scan for secrets had nothing to read: remove what lies there, or make \
                             room for it";
pub const UNREMOVED: &str = "holds what a scan for secrets read and cannot be removed: remove it by hand";
const SCANNED: &str = "sift-scanned";
const SCAN_KEPT: Duration = Duration::from_hours(1);
const MOST_SCANS: usize = 64;
const STDIN_SCAN: &[&str] =
    &["stdin", "--no-banner", "--redact", "--verbose", "--log-level", "warn", "--ignore-gitleaks-allow"];
const SCISSORS: &str = "------------------------ >8 ------------------------";

#[derive(Debug)]
pub enum Unlisted {
    Unversioned { error: io::Error },
    Unreadable { list: PathBuf, error: io::Error },
    Spoiled,
    Missing,
}

impl fmt::Display for Unlisted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unversioned { error } => write!(formatter, "{UNVERSIONED}: {error}"),
            Self::Unreadable { list, error } => write!(formatter, "{} cannot be read: {error}", list.display()),
            Self::Spoiled => formatter.write_str(SPOILED_LIST),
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
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text);
    if text.contains(|letter: char| letter.is_control() && !PARTING.contains(&letter)) {
        return Err(Unlisted::Spoiled);
    }
    let words: Vec<String> =
        text.lines().map(|line| line.trim().to_lowercase()).filter(|line| !folded(line).is_empty()).collect();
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
pub fn open(public: &[Spared], path: &str, words: &[String]) -> Vec<usize> {
    let named = |word: &str| public.iter().any(|entry| entry.file == path && entry.word == hashed(word.as_bytes()));
    (1_usize..).zip(words).filter(|(_, word)| named(word)).map(|(number, _)| number).collect()
}

#[must_use]
pub fn refused(path: &str, text: &[u8], words: &[String]) -> Vec<usize> {
    let open = open(PUBLIC, path, words);
    held(text, words).into_iter().filter(|number| !open.contains(number)).collect()
}

#[must_use]
pub fn made_by(makers: &[u8], words: &[String]) -> Vec<usize> {
    let open = open(MAKERS, IDENTITY, words);
    held(makers, words).into_iter().filter(|number| !open.contains(number)).collect()
}

#[must_use]
pub fn held(text: &[u8], words: &[String]) -> Vec<usize> {
    let texts: Vec<String> = readings(text).iter().map(|read| folded(read)).collect();
    let within = |word: &str| texts.iter().any(|read| read.contains(word));
    (1_usize..).zip(words).filter(|(_, word)| within(&folded(word))).map(|(number, _)| number).collect()
}

#[must_use]
pub fn name_faults(path: &str, words: &[String]) -> Vec<String> {
    held(path.as_bytes(), words)
        .into_iter()
        .map(|number| format!("{path}: its name holds private word {number} {LISTED}"))
        .collect()
}

#[must_use]
pub fn unscannable(path: &str, text: &[u8]) -> Option<String> {
    wide_marked(text).then(|| format!("{path} {WIDE}"))
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let Gathered { words, listed } = match gathered(root) {
        Ok(found) => found,
        Err(unlisted) => return vec![unlisted.to_string()],
    };
    let mut found = Vec::new();
    for path in &listed {
        found.extend(name_faults(path, &words));
        if !root.join(path).is_file() {
            continue;
        }
        match fs::read(root.join(path)) {
            Ok(bytes) => {
                let numbers = refused(path, &bytes, &words);
                found.extend(numbers.into_iter().map(|number| format!("{path} holds private word {number} {LISTED}")));
                found.extend(unscannable(path, &bytes));
                found.extend(traces(path, &bytes));
            }
            Err(error) => found.push(format!("{path} cannot be read: {error}")),
        }
    }
    found
}

#[must_use]
pub fn message_faults(root: &Path, message: &str) -> Vec<String> {
    let words = match listed_words(root) {
        Ok(words) => words,
        Err(unlisted) => return vec![unlisted.to_string()],
    };
    let private = held(message.as_bytes(), &words).into_iter();
    let named = private.map(|number| format!("the commit message holds private word {number} {LISTED}"));
    let placed =
        traced(message).into_iter().map(|number| format!("line {number} of the commit message {MACHINE_NAMED}"));
    named.chain(placed).collect()
}

fn at_path(path: &Path, what: &str, error: &io::Error) -> io::Error {
    io::Error::other(format!("{} {what}: {error}", path.display()))
}

fn clear_scans(folder: &Path) -> io::Result<()> {
    for entry in entries(folder)? {
        let left = entry.file_name().to_string_lossy().starts_with(SCANNED) && entry.path().is_file();
        if left {
            lapse(&entry, SCAN_KEPT, &Wall).map_err(|error| at_path(&entry.path(), UNREMOVED, &error))?;
        }
    }
    Ok(())
}

fn made_scan(folder: &Path, number: usize) -> io::Result<PathBuf> {
    let path = folder.join(format!("{SCANNED}-{}-{number}", std::process::id()));
    match fs::File::create_new(&path) {
        Ok(_made) => Ok(path),
        Err(error) => Err(at_path(&path, UNWRITTEN, &error)),
    }
}

fn own_scan(folder: &Path) -> io::Result<PathBuf> {
    let mut made = made_scan(folder, 0);
    for number in 1..MOST_SCANS {
        if made.is_ok() {
            break;
        }
        made = made_scan(folder, number);
    }
    made
}

pub fn leaking(root: &Path, text: &[u8], scanner: &str) -> io::Result<bool> {
    let folder = own_folder(root)?;
    clear_scans(&folder)?;
    let held = own_scan(&folder)?;
    let mut scan = children::program(scanner);
    scan.args(STDIN_SCAN).current_dir(root);
    let written = fs::write(&held, text).and_then(|()| fs::File::open(&held));
    let status = written.map_err(|error| at_path(&held, UNWRITTEN, &error)).and_then(|scanned| {
        ended(scan.stdin(scanned), ANSWER).map_err(|error| io::Error::other(fault(scanner, &error)))
    });
    fs::remove_file(&held).map_err(|error| at_path(&held, UNREMOVED, &error))?;
    Ok(!status?.success())
}

#[must_use]
pub fn message_leaks(root: &Path, message: &str, scanner: &str) -> Vec<String> {
    match leaking(root, message.as_bytes(), scanner) {
        Ok(false) => Vec::new(),
        Ok(true) => vec![SECRET.to_owned()],
        Err(error) => vec![error.to_string()],
    }
}

#[must_use]
pub fn kept(message: &str) -> &str {
    let mut end = 0_usize;
    for line in message.split_inclusive('\n') {
        if line.trim_end().split_once(' ').is_some_and(|(_, rest)| rest == SCISSORS) {
            break;
        }
        end = end.saturating_add(line.len());
    }
    message.get(..end).unwrap_or(message)
}
