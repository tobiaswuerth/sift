const MARK_ENDS: &[char] = &[' ', '\t', '\r', '\n', ';', '|', '&', '<', '>', ')'];
const MARK_QUOTES: &[char] = &['"', '\'', '\\'];

pub struct Cut<'text> {
    pub taken: &'text str,
    pub rest: &'text str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub name: String,
    pub expanded: bool,
    pub dashed: bool,
}

pub struct Marked<'text> {
    pub mark: Mark,
    pub rest: &'text str,
}

#[must_use]
pub fn marked(text: &str) -> Option<Marked<'_>> {
    let named = text.trim_start_matches('-').trim_start_matches([' ', '\t']);
    let (word, _) = named.split_at_checked(named.find(MARK_ENDS).unwrap_or(named.len()))?;
    let name = word.trim_matches(MARK_QUOTES);
    let rest = named.strip_prefix(word)?;
    let mark = Mark { name: name.to_owned(), expanded: name == word, dashed: text.starts_with('-') };
    name.starts_with(|first: char| first.is_alphabetic() || first == '_').then_some(Marked { mark, rest })
}

#[must_use]
pub fn handed<'text>(text: &'text str, mark: &Mark) -> Option<Cut<'text>> {
    let mut rest = text;
    while !rest.is_empty() {
        let (line, later) = rest.split_once('\n').unwrap_or((rest, ""));
        let ended = line.strip_suffix('\r').unwrap_or(line);
        let ended = if mark.dashed { ended.trim_start_matches('\t') } else { ended };
        if ended == mark.name {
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
