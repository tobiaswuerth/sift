const MOST_LISTED_IN_A_LINE: usize = 3;

#[must_use]
pub fn first_few(names: &[String]) -> String {
    let more = names.len().saturating_sub(MOST_LISTED_IN_A_LINE);
    let mut listed: Vec<String> = names.iter().take(MOST_LISTED_IN_A_LINE).cloned().collect();
    if more > 0 {
        listed.push(format!("{more} more"));
    }
    let last = listed.pop().unwrap_or_default();
    if listed.is_empty() { last } else { format!("{} and {last}", listed.join(", ")) }
}
