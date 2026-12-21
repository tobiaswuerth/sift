pub(crate) struct Scanned {
    pub(crate) text: String,
    pub(crate) next: usize,
}

pub(crate) fn chars(code: &str) -> Vec<char> {
    code.chars().collect()
}

pub(crate) fn at(chars: &[char], index: usize) -> Option<char> {
    chars.get(index).copied()
}

pub(crate) fn quoted(chars: &[char], start: usize) -> Scanned {
    let mut text = String::new();
    let mut index = start.saturating_add(1);
    while let Some(letter) = at(chars, index) {
        if letter == '"' {
            return Scanned { text, next: index.saturating_add(1) };
        }
        text.push(letter);
        index = index.saturating_add(1);
    }
    Scanned { text, next: index }
}

pub(crate) fn escaped(chars: &[char], start: usize) -> Scanned {
    let next = start.saturating_add(1);
    let text = at(chars, next).map_or_else(String::new, |letter| letter.to_string());
    Scanned { text, next: next.saturating_add(1) }
}

pub(crate) fn bracketed(chars: &[char], start: usize) -> Scanned {
    let mut text = String::new();
    let mut index = start.saturating_add(1);
    while let Some(letter) = at(chars, index) {
        if letter == ']' {
            return Scanned { text, next: index.saturating_add(1) };
        }
        text.push(letter);
        index = index.saturating_add(1);
    }
    Scanned { text, next: index }
}

pub(crate) fn text_literal(chars: &[char], start: usize, letter: char) -> Scanned {
    if letter == '"' { quoted(chars, start) } else { escaped(chars, start) }
}

pub(crate) fn skip_one(chars: &[char], start: usize) -> usize {
    if at(chars, start.saturating_add(1)).is_some() { start.saturating_add(2) } else { start.saturating_add(1) }
}

pub(crate) fn prefixed(chars: &[char], start: usize, word: &str) -> bool {
    word.chars().enumerate().all(|(offset, letter)| {
        at(chars, start.saturating_add(offset)).is_some_and(|found| found.eq_ignore_ascii_case(&letter))
    })
}

pub(crate) fn currency(content: &str) -> Option<&str> {
    let rest = content.strip_prefix('$')?;
    let symbol = rest.split_once('-').map_or(rest, |(head, _)| head);
    (!symbol.is_empty()).then_some(symbol)
}
