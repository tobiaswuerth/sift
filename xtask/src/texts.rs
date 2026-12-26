const WIDE_MARKS: [&[u8]; 2] = [&[0xff, 0xfe], &[0xfe, 0xff]];
const INVISIBLE: &[char] = &['\u{ad}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}'];

#[must_use]
pub fn wide_marked(bytes: &[u8]) -> bool {
    WIDE_MARKS.iter().any(|mark| bytes.starts_with(mark))
}

#[must_use]
pub fn folded(text: &str) -> String {
    let seen: String = text.chars().filter(|letter| !INVISIBLE.contains(letter)).collect();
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
