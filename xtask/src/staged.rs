use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use crate::files::git;
use crate::machines::traces;
use crate::private::{LISTED, held, listed_words, name_faults, spared};

pub const PARTIAL: &str = "differs from what the commit would hold: the bar checks the working tree, so stage it whole or set the change aside";
pub const UNTRACKED: &str =
    "is not tracked, so the commit would lack what the bar checks: stage it, remove it, or let .gitignore name it";

fn names(root: &Path, arguments: &[&str]) -> io::Result<BTreeSet<String>> {
    let listed = git(root, arguments)?;
    Ok(listed.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

fn beside(root: &Path) -> io::Result<Vec<String>> {
    if names(root, &["diff", "--cached", "--name-only", "-z"])?.is_empty() {
        return Ok(Vec::new());
    }
    let changed = names(root, &["diff", "--name-only", "-z"])?;
    let untracked = names(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    let changed = changed.iter().map(|path| format!("{path} {PARTIAL}"));
    let untracked = untracked.iter().map(|path| format!("{path} {UNTRACKED}"));
    Ok(changed.chain(untracked).collect())
}

fn staged_faults(root: &Path, words: &[String]) -> io::Result<Vec<String>> {
    let staged = names(root, &["diff", "--cached", "--name-only", "-z", "--diff-filter=ACMR"])?;
    let mut found = beside(root)?;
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
