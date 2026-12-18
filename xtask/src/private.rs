use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::files::{present, private_list};

pub const PUBLIC: &[&str] = &["LICENSE"];
pub const MISSING: &str = "the git folder's info/private names no private words: write one per line there (names, \
                           addresses, folders of this machine); it is never tracked";
pub const LISTED: &str = "of the git folder's info/private: remove it";
pub const UNVERSIONED: &str = "the private-word check needs a git repository";

struct Listing {
    listed: Vec<String>,
    list: PathBuf,
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let located = private_list(root).and_then(|list| Ok(Listing { listed: present(root)?, list }));
    let Listing { list, listed } = match located {
        Ok(located) => located,
        Err(error) => return vec![format!("{UNVERSIONED}: {error}")],
    };
    let text = match fs::read_to_string(&list) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return vec![format!("{} cannot be read: {error}", list.display())],
    };
    let words: Vec<String> =
        text.lines().map(|line| line.trim().to_lowercase()).filter(|line| !line.is_empty()).collect();
    if words.is_empty() {
        return vec![MISSING.to_owned()];
    }
    let mut found = Vec::new();
    for path in listed.iter().filter(|path| !PUBLIC.contains(&path.as_str()) && root.join(path).is_file()) {
        let bytes = match fs::read(root.join(path)) {
            Ok(bytes) => bytes,
            Err(error) => {
                found.push(format!("{path} cannot be read: {error}"));
                continue;
            }
        };
        let held = String::from_utf8_lossy(&bytes).to_lowercase();
        for (number, _) in (1_usize..).zip(&words).filter(|(_, word)| held.contains(word.as_str())) {
            found.push(format!("{path} holds private word {number} {LISTED}"));
        }
    }
    found
}
