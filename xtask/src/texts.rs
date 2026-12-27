use std::ops::RangeInclusive;

const LITTLE_MARK: &[u8] = &[0xff, 0xfe];
const BIG_MARK: &[u8] = &[0xfe, 0xff];
const WIDEST_LITTLE_MARK: &[u8] = &[0xff, 0xfe, 0, 0];
const WIDEST_BIG_MARK: &[u8] = &[0, 0, 0xfe, 0xff];
const INVISIBLE: &[RangeInclusive<char>] = &[
    '\u{ad}'..='\u{ad}',
    '\u{34f}'..='\u{34f}',
    '\u{61c}'..='\u{61c}',
    '\u{180e}'..='\u{180e}',
    '\u{200b}'..='\u{200f}',
    '\u{202a}'..='\u{202e}',
    '\u{2060}'..='\u{2064}',
    '\u{2066}'..='\u{2069}',
    '\u{fe00}'..='\u{fe0f}',
    '\u{feff}'..='\u{feff}',
];
const SCHEME_END: &str = "://";

fn paired(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, left) = bytes.as_chunks::<2>();
    let letters = char::decode_utf16(pairs.iter().copied().map(unit)).collect::<Result<String, _>>();
    letters.ok().filter(|_| left.is_empty())
}

fn widest(bytes: &[u8], letter: fn([u8; 4]) -> u32) -> Option<String> {
    let (letters, left) = bytes.as_chunks::<4>();
    let text = letters.iter().copied().map(letter).map(char::from_u32).collect::<Option<String>>();
    text.filter(|_| left.is_empty())
}

fn decoded(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(WIDEST_LITTLE_MARK) {
        return widest(rest, u32::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(WIDEST_BIG_MARK) {
        return widest(rest, u32::from_be_bytes);
    }
    let little = bytes.strip_prefix(LITTLE_MARK).map(|rest| paired(rest, u16::from_le_bytes));
    little.or_else(|| bytes.strip_prefix(BIG_MARK).map(|rest| paired(rest, u16::from_be_bytes))).flatten()
}

#[must_use]
pub fn nameless(text: &str) -> String {
    let mut parts = text.split(SCHEME_END);
    let mut found = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let word = part.split(char::is_whitespace).next().unwrap_or_default();
        let kept = word.rfind('@').map_or(0, |at| at.saturating_add(1));
        found.extend([SCHEME_END, part.get(kept..).unwrap_or_default()]);
    }
    found
}

#[must_use]
pub fn wide_marked(bytes: &[u8]) -> bool {
    decoded(bytes).is_some_and(|text| !text.contains('\0'))
}

#[must_use]
pub fn folded(text: &str) -> String {
    let seen: String = text.chars().filter(|letter| !INVISIBLE.iter().any(|unseen| unseen.contains(letter))).collect();
    seen.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

#[must_use]
pub fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
    String::from_utf16_lossy(&units)
}

fn latin(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

#[must_use]
pub fn wide_readings(bytes: &[u8]) -> Vec<String> {
    if !bytes.contains(&0) {
        return Vec::new();
    }
    let whole = [bytes, &[0, 0]].concat();
    vec![wide(&whole), wide(whole.get(1..).unwrap_or_default())]
}

#[must_use]
pub fn readings(bytes: &[u8]) -> Vec<String> {
    let mut found = vec![String::from_utf8_lossy(bytes).into_owned()];
    found.extend(wide_readings(bytes));
    if std::str::from_utf8(bytes).is_err() {
        found.push(latin(bytes));
    }
    found
}
