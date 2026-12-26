use std::collections::BTreeSet;
use std::path::Path;

use crate::coverage::{proves, within};
use crate::ratchet;

const AMONG_TESTS: &str = "/tests/";

struct Suite {
    class: String,
    mark: String,
}

fn suite(path: &str, root: &str) -> Option<Suite> {
    let relative = within(path, root)?;
    let (package, file) = relative.split_once(AMONG_TESTS)?;
    let name = file.split(['/', '.']).next()?;
    Some(Suite { class: format!("{}::{name}", ratchet::name(package)), mark: format!("_{}{name}", name.len()) })
}

fn spelled(symbol: &str) -> Option<String> {
    let mut rest = symbol;
    let mut names = Vec::new();
    while !rest.is_empty() {
        let counted = if rest.starts_with('s') { rest.split_once('_')?.1 } else { rest };
        let (length, marked) = counted.split_at(counted.find(|letter: char| !letter.is_ascii_digit())?);
        let text = marked.strip_prefix('_').unwrap_or(marked);
        let (name, after) = text.split_at_checked(length.parse().ok()?)?;
        names.push(name);
        rest = after;
    }
    Some(names.join("::"))
}

fn ran(suite: &Suite, entry: &str) -> Option<String> {
    let (count, symbol) = entry.split_once(',')?;
    let (_, path) = symbol.split_once(&suite.mark)?;
    if !proves(count.parse().ok()?) {
        return None;
    }
    Some(format!("{} {}", suite.class, spelled(path)?))
}

#[must_use]
pub fn attended(text: &str, root: &Path) -> BTreeSet<String> {
    let root = root.to_string_lossy().replace('\\', "/");
    let mut current: Option<Suite> = None;
    let mut found = BTreeSet::new();
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("SF:") {
            current = suite(path, &root);
        } else if let (Some(suite), Some(entry)) = (current.as_ref(), line.strip_prefix("FNDA:")) {
            found.extend(ran(suite, entry));
        }
    }
    found
}
