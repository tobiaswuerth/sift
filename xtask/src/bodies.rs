const MARK_ENDS: &[char] = &[' ', '\t', '\r', '\n', ';', '|', '&', '<', '>', ')'];
const MARK_QUOTES: &[char] = &['"', '\'', '\\'];

pub struct Cut<'text> {
    pub taken: &'text str,
    pub rest: &'text str,
}

#[must_use]
pub fn marked(text: &str) -> Option<Cut<'_>> {
    let named = text.trim_start_matches('-').trim_start_matches([' ', '\t']);
    let (word, _) = named.split_at_checked(named.find(MARK_ENDS).unwrap_or(named.len()))?;
    let taken = word.trim_matches(MARK_QUOTES);
    let rest = named.strip_prefix(word)?;
    taken.starts_with(|first: char| first.is_alphabetic() || first == '_').then_some(Cut { taken, rest })
}

#[must_use]
pub fn handed<'text>(text: &'text str, mark: &str) -> Option<Cut<'text>> {
    let mut rest = text;
    while !rest.is_empty() {
        let (line, later) = rest.split_once('\n').unwrap_or((rest, ""));
        if line.trim() == mark {
            let taken = text.strip_suffix(rest).unwrap_or_default();
            return Some(Cut { taken, rest: later });
        }
        rest = later;
    }
    None
}

#[must_use]
pub fn here_string(text: &str, quote: char) -> Option<Cut<'_>> {
    let (_, lines) = text.split_once('\n').filter(|(opening, _)| opening.trim().is_empty())?;
    let closing = format!("{quote}@");
    if let Some(rest) = lines.strip_prefix(&closing) {
        return Some(Cut { taken: "", rest });
    }
    let (taken, rest) = lines.split_once(&format!("\n{closing}"))?;
    Some(Cut { taken, rest })
}
