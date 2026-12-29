use sift_core::num::wide;

const MOST_LISTED_IN_A_LINE: usize = 3;

#[must_use]
pub fn first_few(names: &[String]) -> String {
    first_of(names, wide(names.len()))
}

#[must_use]
pub fn first_of(names: &[String], count: u64) -> String {
    let mut listed: Vec<String> = names.iter().take(MOST_LISTED_IN_A_LINE).cloned().collect();
    let more = count.saturating_sub(wide(listed.len()));
    if more > 0 {
        listed.push(format!("{more} more"));
    }
    let last = listed.pop().unwrap_or_default();
    if listed.is_empty() { last } else { format!("{} and {last}", listed.join(", ")) }
}
