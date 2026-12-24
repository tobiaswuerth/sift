use std::cell::LazyCell;

use sift_core::text::Kind;

pub(crate) struct Titled {
    pub(crate) level: u8,
    pub(crate) title: String,
}

pub(crate) struct Tract {
    pub(crate) kind: Kind,
    pub(crate) text: String,
    pub(crate) lines: usize,
}

pub(crate) fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub(crate) fn key(text: &str) -> String {
    plain(text).trim_start_matches(|letter: char| letter.is_ascii_digit() || matches!(letter, '.' | ' ')).to_owned()
}

pub(crate) fn sectioned(text: &str, titles: &[Titled]) -> Vec<Tract> {
    let lines: Vec<&str> = text.lines().collect();
    let keys = LazyCell::new(|| lines.iter().map(|line| key(line)).collect::<Vec<String>>());
    let between = |from: usize, until: usize| {
        let lines = lines.get(from..until).unwrap_or_default();
        let parts = lines.split(|line| line.trim().is_empty());
        parts.map(|part| Tract { kind: Kind::Paragraph, text: part.join("\n"), lines: part.len() })
    };
    let mut tracts = Vec::new();
    let mut from = 0;
    for titled in titles {
        let wanted = key(&titled.title);
        let found = keys.iter().enumerate().skip(from).find(|(_, held)| !wanted.is_empty() && **held == wanted);
        let kind = Kind::Heading(titled.level);
        if let Some((at, _)) = found {
            tracts.extend(between(from, at));
            tracts.push(Tract { kind, text: lines.get(at).copied().unwrap_or_default().to_owned(), lines: 1 });
            from = at.saturating_add(1);
        } else {
            tracts.push(Tract { kind, text: titled.title.clone(), lines: 0 });
        }
    }
    tracts.extend(between(from, lines.len()));
    tracts
}
