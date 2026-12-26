#[must_use]
pub fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
    String::from_utf16_lossy(&units)
}

#[must_use]
pub fn readings(text: &str) -> Vec<String> {
    let mut found = vec![text.to_owned()];
    if text.contains('\0') {
        let bytes = &[text.as_bytes(), &[0, 0]].concat();
        found.push(wide(bytes));
        found.push(wide(bytes.get(1..).unwrap_or_default()));
    }
    found
}
