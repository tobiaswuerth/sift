use std::path::Path;

use crate::machines::endings;
use crate::notices::NOTICES_FILE;
use crate::private::{LISTED, Spared, Unlisted, held, listed_words, open};

pub const UNREWRITTEN: &str = "the package step rewrites the folders of its builder, so name the one it misses in \
                               xtask/src/package.rs";
const SOURCE: &str = ".rs";

pub struct Unwelcome {
    pub words: Vec<String>,
    pub open: Vec<usize>,
    pub folders: Vec<String>,
}

impl Unwelcome {
    pub fn read(root: &Path, public: &[Spared], folders: Vec<String>) -> Result<Self, Unlisted> {
        let words = listed_words(root)?;
        let built = public.iter().map(|entry| entry.file).filter(|file| file.ends_with(SOURCE));
        Ok(Self { open: built.flat_map(|file| open(public, file, &words)).collect(), words, folders })
    }
}

#[must_use]
pub fn faults(path: &str, bytes: &[u8], sought: &Unwelcome) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let named = endings(&text, &sought.folders);
    let mut found = Vec::new();
    if let Some(first) = named.first() {
        found.push(format!(
            "{path} names a folder of this machine {} times, first `{first}`: {UNREWRITTEN}",
            named.len()
        ));
    }
    if !path.ends_with(NOTICES_FILE) {
        let private = held(&text, &sought.words).into_iter().filter(|number| !sought.open.contains(number));
        found.extend(private.map(|number| format!("{path} holds private word {number} {LISTED}")));
    }
    found
}
