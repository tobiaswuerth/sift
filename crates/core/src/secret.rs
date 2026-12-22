#[must_use]
pub fn same(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    let longest = one.len().max(other.len());
    let differ = (0..longest).fold(one.len() ^ other.len(), |differ, place| {
        let left = one.get(place).copied().unwrap_or_default();
        let right = other.get(place).copied().unwrap_or_default();
        differ | usize::from(left ^ right)
    });
    differ == 0
}
