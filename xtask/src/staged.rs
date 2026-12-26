use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use crate::files::{OWN_IGNORES, git, git_bytes};
use crate::machines::traces;
use crate::private::{LISTED, listed_words, name_faults, refused, unscannable};

pub const PARTIAL: &str = "differs from what the commit would hold: the bar checks the working tree, so stage it whole or set the change aside";
pub const UNWATCHED: &str = "is marked so that git does not look at it, so the commit may lack what the bar checks: clear \
                          the mark with `git update-index --no-assume-unchanged --no-skip-worktree`";
pub const OTHER_ENDS: &str = "holds line ends of Windows, which the commit will not hold, so the bar checks other \
                              bytes than are committed: write it with plain line ends";
const STAGED: &[&str] = &["diff", "--cached", "--name-only", "-z"];
const SEEN_MARKS: &[char] = &['H', 'M', 'R', 'C', 'K', '?'];
const WINDOWS_ENDS: &[&str] = &["w/crlf", "w/mixed"];
const COMMITTED_ENDS: &str = "i/lf";
pub const UNCOMMITTED: &str = "is staged and not committed, so what leaves is not the tree the bar judged: commit it or \
                                take it out of the index";
pub const UNTRACKED: &str =
    "is not tracked, so the commit would lack what the bar checks: stage it, remove it, or let .gitignore name it";

fn names(root: &Path, arguments: &[&str]) -> io::Result<BTreeSet<String>> {
    let listed = git(root, arguments)?;
    Ok(listed.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

fn beside(root: &Path) -> io::Result<Vec<String>> {
    if names(root, STAGED)?.is_empty() { Ok(Vec::new()) } else { astray(root) }
}

pub fn unrested(root: &Path) -> io::Result<Vec<String>> {
    let staged = names(root, STAGED)?;
    let waiting = staged.iter().map(|path| format!("{path} {UNCOMMITTED}"));
    Ok(waiting.chain(astray(root)?).collect())
}

fn astray(root: &Path) -> io::Result<Vec<String>> {
    let changed = names(root, &["diff", "--name-only", "-z"])?;
    let untracked = names(root, &["ls-files", "--others", OWN_IGNORES, "-z"])?;
    let changed = changed.iter().map(|path| format!("{path} {PARTIAL}"));
    let untracked = untracked.iter().map(|path| format!("{path} {UNTRACKED}"));
    Ok(changed.chain(untracked).chain(unseen(root)?).chain(other_ends(root)?).collect())
}

fn unseen(root: &Path) -> io::Result<Vec<String>> {
    let marked = names(root, &["ls-files", "-v", "-z"])?.into_iter().filter_map(|entry| {
        let (mark, path) = entry.split_once(' ')?;
        (!mark.starts_with(SEEN_MARKS)).then(|| format!("{path} {UNWATCHED}"))
    });
    Ok(marked.collect())
}

fn other_ends(root: &Path) -> io::Result<Vec<String>> {
    let differing = names(root, &["ls-files", "--eol", "-z"])?.into_iter().filter_map(|entry| {
        let (ends, path) = entry.split_once('\t')?;
        let mut held = ends.split_whitespace();
        let apart = held.next() == Some(COMMITTED_ENDS) && held.next().is_some_and(|tree| WINDOWS_ENDS.contains(&tree));
        apart.then(|| format!("{path} {OTHER_ENDS}"))
    });
    Ok(differing.collect())
}

fn staged_faults(root: &Path, words: &[String]) -> io::Result<Vec<String>> {
    let staged = names(root, &["diff", "--cached", "--name-only", "-z", "--diff-filter=ACMRT"])?;
    let mut found = beside(root)?;
    for path in &staged {
        found.extend(name_faults(path, words));
        let text = git_bytes(root, &["show", &format!(":{path}")])?;
        let numbers = refused(path, &text, words);
        found
            .extend(numbers.into_iter().map(|number| format!("{path} as staged holds private word {number} {LISTED}")));
        found.extend(unscannable(path, &text));
        found.extend(traces(path, &text));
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
