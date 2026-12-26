use std::path::Path;

use crate::machines::endings;
use crate::notices::NOTICES_FILE;
use crate::private::{LISTED, Spared, Unlisted, listed_words, open};
use crate::texts::wide;

pub const UNREWRITTEN: &str = "the package step rewrites the folders of its builder, so name the one it misses in \
                               xtask/src/package.rs";
const SOURCE: &str = ".rs";
const LEAST_RUN: usize = 4;
const LAST_LATIN: char = '\u{24f}';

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

const fn readable(letter: char) -> bool {
    letter <= LAST_LATIN && !letter.is_control()
}

struct Stretch {
    letters: Vec<char>,
    starts: Vec<usize>,
    lowered: String,
}

impl Stretch {
    fn of(text: &str) -> Self {
        let mut run = Self { letters: text.chars().collect(), starts: Vec::new(), lowered: String::new() };
        for letter in &run.letters {
            run.starts.push(run.lowered.len());
            run.lowered.extend(letter.to_lowercase());
        }
        run
    }

    fn borders(&self, at: usize) -> bool {
        let place = self.starts.partition_point(|start| *start < at);
        let before = place.checked_sub(1).and_then(|before| self.letters.get(before));
        let (Some(before), Some(after)) = (before, self.letters.get(place)) else { return true };
        let joined = before.is_alphanumeric() && after.is_alphanumeric();
        let stepped = before.is_lowercase() && after.is_uppercase();
        !joined || stepped
    }

    fn holds(&self, word: &str) -> bool {
        let ends = |start: usize| start.saturating_add(word.len());
        self.lowered.match_indices(word).any(|(start, _)| self.borders(start) && self.borders(ends(start)))
    }
}

struct Scanned {
    text: String,
    lowered: String,
}

impl Scanned {
    fn holds(&self, word: &str) -> bool {
        if !self.lowered.contains(word) || !word.chars().all(readable) {
            return self.lowered.contains(word);
        }
        let runs = self.text.split(|letter| !readable(letter)).filter(|run| run.chars().count() >= LEAST_RUN);
        runs.map(Stretch::of).any(|run| run.holds(word))
    }
}

fn whole(bytes: &[u8], words: &[String]) -> Vec<usize> {
    let texts = [String::from_utf8_lossy(bytes).into_owned(), wide(bytes), wide(bytes.get(1..).unwrap_or_default())];
    let readings = texts.map(|text| Scanned { lowered: text.to_lowercase(), text });
    let held = |word: &str| readings.iter().any(|reading| reading.holds(word));
    (1_usize..).zip(words).filter(|(_, word)| held(word)).map(|(number, _)| number).collect()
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
        let private = whole(bytes, &sought.words).into_iter().filter(|number| !sought.open.contains(number));
        found.extend(private.map(|number| format!("{path} holds private word {number} {LISTED}")));
    }
    found
}
