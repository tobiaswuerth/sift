use std::collections::BTreeMap;

use crate::sources::Source;

pub const MOST_METHODS: usize = 10;

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for source in sources {
        for (owner, methods) in owners(&source.lines) {
            *counts.entry((source.package(), owner)).or_default() += methods;
        }
    }
    let crowded = counts.into_iter().filter(|(_, methods)| *methods > MOST_METHODS);
    crowded
        .map(|((package, owner), methods)| {
            format!("{package}: {owner} has {methods} methods, the most is {MOST_METHODS}: split it")
        })
        .collect()
}

fn owners(lines: &[String]) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    let mut open: Option<(String, usize)> = None;
    let mut header = String::new();
    for line in lines {
        if open.is_some() {
            if line == "}" {
                found.extend(open.take());
            } else if method(line) {
                open = open.map(|(name, methods)| (name, methods + 1));
            }
        } else if !header.is_empty() || opens(line) {
            header.push_str(line);
            if line.ends_with('{') {
                open = owner(&header).map(|name| (name, 0));
            }
            if line.ends_with('{') || line.ends_with('}') || line.ends_with(';') {
                header.clear();
            }
        }
    }
    found
}

fn opens(line: &str) -> bool {
    let bare = ["pub(crate) ", "pub "].iter().find_map(|seen| line.strip_prefix(seen)).unwrap_or(line);
    line.starts_with("impl ") || line.starts_with("impl<") || bare.starts_with("trait ")
}

fn owner(header: &str) -> Option<String> {
    if let Some((_, named)) = header.split_once("trait ") {
        return Some(name(named));
    }
    if header.contains(" for ") {
        return None;
    }
    Some(name(past_generics(header.strip_prefix("impl").unwrap_or(header))))
}

fn name(text: &str) -> String {
    text.trim_start().chars().take_while(|letter| letter.is_alphanumeric() || *letter == '_').collect()
}

fn past_generics(rest: &str) -> &str {
    let mut depth = 0_usize;
    let mut before = ' ';
    for (place, letter) in rest.char_indices() {
        match letter {
            '<' => depth += 1,
            '>' if before != '-' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return rest.get(place..).unwrap_or_default().trim_start_matches('>');
        }
        before = letter;
    }
    rest
}

fn method(line: &str) -> bool {
    let body = line.strip_prefix("    ").unwrap_or_default();
    let body = ["pub(crate) ", "pub(super) ", "pub "].iter().find_map(|seen| body.strip_prefix(seen)).unwrap_or(body);
    let body = ["const ", "async ", "unsafe "].iter().fold(body, |body, word| body.strip_prefix(word).unwrap_or(body));
    body.starts_with("fn ")
}
