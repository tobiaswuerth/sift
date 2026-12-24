use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use crate::files::git;
use crate::machines::traces;
use crate::private::{LISTED, held, listed_words, name_faults, spared};

pub const PARTIAL: &str =
    "is staged with changes beside it: the bar checks the working tree, so stage the whole file or set the rest aside";

fn names(root: &Path, arguments: &[&str]) -> io::Result<BTreeSet<String>> {
    let listed = git(root, arguments)?;
    Ok(listed.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

fn staged_faults(root: &Path, words: &[String]) -> io::Result<Vec<String>> {
    let staged = names(root, &["diff", "--cached", "--name-only", "-z", "--diff-filter=ACMR"])?;
    let changed = names(root, &["diff", "--name-only", "-z"])?;
    let mut found: Vec<String> = staged.intersection(&changed).map(|path| format!("{path} {PARTIAL}")).collect();
    for path in staged.iter().filter(|path| !spared(path)) {
        found.extend(name_faults(path, words));
        let text = git(root, &["show", &format!(":{path}")])?;
        let numbers = held(&text, words);
        found
            .extend(numbers.into_iter().map(|number| format!("{path} as staged holds private word {number} {LISTED}")));
        found.extend(traces(path, text.as_bytes()));
    }
    Ok(found)
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let words = match listed_words(root) {
        Ok(words) => words,
        Err(unlisted) => return vec![unlisted.to_string()],
    };
    staged_faults(root, &words).unwrap_or_else(|error| vec![format!("git cannot show the staged files: {error}")])
}
