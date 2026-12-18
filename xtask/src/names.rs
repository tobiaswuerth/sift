use std::collections::HashMap;

use crate::sources::Source;

const KINDS: &[&str] = &["const fn ", "fn ", "struct ", "enum ", "trait ", "const ", "type ", "static "];

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let product = uses(sources.iter().filter(|source| !source.test() && !source.support()));
    let all = uses(sources.iter());
    let mut found = Vec::new();
    for source in sources.iter().filter(|source| !source.test()) {
        let seen = if source.support() { &all } else { &product };
        for (number, line) in (1_usize..).zip(&source.lines) {
            let unused = declared(line).filter(|name| seen.get(name).copied().unwrap_or(0) < 2);
            if let Some(name) = unused {
                let advice = "is public and unused: remove it or use it";
                found.push(format!("{}:{}: {name} {advice}", source.path, number));
            }
        }
    }
    found
}

fn uses<'a>(sources: impl Iterator<Item = &'a Source>) -> HashMap<&'a str, usize> {
    let mut counts = HashMap::new();
    for line in sources.flat_map(|source| &source.lines) {
        for word in line.split(|letter: char| !named(letter)).filter(|word| !word.is_empty()) {
            let count = counts.entry(word).or_default();
            *count = usize::saturating_add(*count, 1);
        }
    }
    counts
}

fn declared(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("pub ")?;
    let name = KINDS.iter().find_map(|kind| rest.strip_prefix(kind))?;
    name.get(..name.find(|letter: char| !named(letter)).unwrap_or(name.len()))
}

fn named(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}
