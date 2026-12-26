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
    if found.len() == 1 && std::str::from_utf8(bytes).is_err() {
        found.push(latin(bytes));
    }
    found
}
