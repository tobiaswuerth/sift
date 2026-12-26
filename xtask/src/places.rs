use std::collections::BTreeSet;

const LOCAL_SHARES: &[&str] = &[
    "//?/unc/localhost/",
    "//?/unc/127.0.0.1/",
    "//./unc/localhost/",
    "//./unc/127.0.0.1/",
    "//?/",
    "//./",
    "//localhost/",
    "//127.0.0.1/",
];
const DRIVE_MOUNTS: &[&str] = &["/cygdrive/", "/mnt/", "/"];
const MOST_SPELLINGS: usize = 64;
const PROVIDERS: &[&str] = &["microsoft.powershell.core/filesystem::", "filesystem::"];
pub const UNREAD_MARK: &str = "{..}";

fn behind<'path>(path: &'path str, lead: &str) -> Option<&'path str> {
    let (head, rest) = path.split_at_checked(lead.len())?;
    head.eq_ignore_ascii_case(lead).then_some(rest)
}

fn drive(rest: &str) -> Option<String> {
    let mut letters = rest.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    let folder = letters.as_str().trim_start_matches(['$', ':']);
    (folder.is_empty() || folder.starts_with('/')).then(|| format!("{letter}:/{folder}"))
}

fn spelled(word: &str) -> String {
    let written = word.replace('\\', "/");
    let within = PROVIDERS.iter().find_map(|provider| behind(&written, provider)).map(str::to_owned);
    let written = within.unwrap_or(written);
    if let Some(rest) = LOCAL_SHARES.iter().find_map(|share| behind(&written, share)) {
        return drive(rest.trim_start_matches('/')).unwrap_or_else(|| written.clone());
    }
    DRIVE_MOUNTS.iter().find_map(|mount| behind(&written, mount).and_then(drive)).unwrap_or(written)
}

#[must_use]
pub fn absolute(word: &str) -> bool {
    word.starts_with(['/', '\\', '~']) || word.chars().nth(1) == Some(':')
}

fn component(part: &str) -> &str {
    if part == ".." { part } else { part.split(':').next().unwrap_or(part).trim_end_matches(['.', ' ']) }
}

fn settled(path: &str) -> String {
    let lead = ["//", "/"].into_iter().find(|lead| path.starts_with(lead)).unwrap_or_default();
    let fixed = usize::from(lead.is_empty());
    let mut parts = path.split('/');
    let mut kept: Vec<&str> = parts.next().filter(|first| !first.is_empty()).into_iter().collect();
    for part in parts.map(component) {
        match part {
            "" => {}
            ".." => kept.truncate(kept.len().saturating_sub(1).max(fixed)),
            named => kept.push(named),
        }
    }
    format!("{lead}{}", kept.join("/"))
}

#[must_use]
pub fn placed(stand: &str, word: &str) -> String {
    let named = spelled(word);
    settled(&if absolute(&named) { named } else { format!("{}/{named}", spelled(stand)) })
}

#[must_use]
pub fn beneath<'place>(place: &'place str, top: &str) -> Option<Vec<&'place str>> {
    let mut parts = place.split('/');
    top.split('/')
        .all(|own| parts.next().is_some_and(|part| part.to_lowercase() == own.to_lowercase()))
        .then(|| parts.collect())
}

enum Glyph {
    Any,
    One,
    Letter(char),
}

fn glyphs(pattern: &str) -> Vec<Glyph> {
    let mut found = Vec::new();
    let mut rest = pattern;
    while let Some(letter) = rest.chars().next() {
        rest = rest.strip_prefix(letter).unwrap_or_default();
        let class = rest.split_once(']').filter(|_| letter == '[');
        found.push(match letter {
            '*' => Glyph::Any,
            '?' => Glyph::One,
            _ if class.is_some() => Glyph::One,
            _ => Glyph::Letter(letter),
        });
        rest = class.map_or(rest, |(_, after)| after);
    }
    found
}

#[must_use]
pub fn fits(pattern: &str, name: &str) -> bool {
    let letters: Vec<char> = name.to_lowercase().chars().collect();
    let mut reached = BTreeSet::from([0_usize]);
    for glyph in glyphs(&pattern.to_lowercase()) {
        let fitting = |at: &usize| match glyph {
            Glyph::Letter(wanted) => letters.get(*at) == Some(&wanted),
            Glyph::Any | Glyph::One => *at < letters.len(),
        };
        reached = match (&glyph, reached.first()) {
            (Glyph::Any, Some(first)) => (*first..=letters.len()).collect(),
            _ => reached.iter().filter(|at| fitting(at)).map(|at| at.saturating_add(1)).collect(),
        };
    }
    reached.contains(&letters.len())
}

struct Choice<'word> {
    before: &'word str,
    among: Vec<&'word str>,
    after: &'word str,
}

fn choice(word: &str) -> Option<Choice<'_>> {
    let (head, after) = word.split_once('}')?;
    let (before, inner) = head.rsplit_once('{')?;
    inner.contains(',').then(|| Choice { before, among: inner.split(',').collect(), after })
}

#[must_use]
pub fn ranged(word: &str) -> bool {
    word.split('{').skip(1).any(|opened| opened.split_once('}').is_some_and(|(inner, _)| inner.contains("..")))
}

#[must_use]
pub fn spellings(word: &str) -> Vec<String> {
    let (mut ready, mut open) = (Vec::new(), vec![word.to_owned()]);
    while let Some(one) = open.pop() {
        let Some(Choice { before, among, after }) = choice(&one) else {
            ready.push(one);
            continue;
        };
        let many = ready.len().saturating_add(open.len()).saturating_add(among.len()) > MOST_SPELLINGS;
        let among = if many { vec!["*"] } else { among };
        open.extend(among.into_iter().map(|chosen| format!("{before}{chosen}{after}")));
    }
    ready
}
