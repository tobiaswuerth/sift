const JOINING: &[char] = &['&', '|', '<', '>', '=', ':', '.'];
const CONTINUING: &[char] = &[' ', '\t', '\n', '\r'];

struct Literal {
    text: String,
    length: usize,
}

fn raw(rest: &str) -> Option<Literal> {
    let marked = rest.strip_prefix('r')?;
    let inside = marked.trim_start_matches('#').strip_prefix('"')?;
    let hashes = marked.chars().take_while(|letter| *letter == '#').count();
    let end = format!("\"{}", "#".repeat(hashes));
    let (held, after) = inside.split_once(&end)?;
    let length = rest.len().saturating_sub(after.len());
    let opening = length.saturating_sub(held.len()).saturating_sub(end.len());
    let start = rest.get(..opening)?;
    Some(Literal { text: format!("{start}{held}{end}"), length })
}

fn quoted(rest: &str) -> Option<Literal> {
    let mut text = String::new();
    let (mut escaped, mut continued) = (false, false);
    for (at, letter) in rest.char_indices() {
        let begins = escaped && letter == '\n';
        continued = CONTINUING.contains(&letter) && (continued || begins);
        if continued {
            text.truncate(text.len().saturating_sub(usize::from(begins)));
            escaped = false;
            continue;
        }
        text.push(letter);
        if letter == '"' && at > 0 && !escaped {
            return Some(Literal { text, length: at.saturating_add(1) });
        }
        escaped = letter == '\\' && !escaped;
    }
    None
}

fn character(rest: &str) -> Option<Literal> {
    let inside = rest.strip_prefix('\'')?;
    let first = inside.chars().next()?;
    let escape =
        inside.strip_prefix('\\').and_then(|escape| escape.char_indices().skip(1).find(|(_, end)| *end == '\''));
    let close = escape.map_or_else(|| first.len_utf8(), |(at, _)| at.saturating_add(1));
    let length = close.saturating_add(2);
    let text = rest.get(..length).filter(|text| text.ends_with('\''))?;
    Some(Literal { text: text.to_owned(), length })
}

fn literal(rest: &str) -> Option<Literal> {
    match rest.chars().next()? {
        '"' => quoted(rest),
        '\'' => character(rest),
        _ => raw(rest),
    }
}

fn joins(kept: &str, letter: char) -> bool {
    JOINING.contains(&letter) && kept.ends_with(letter)
}

#[must_use]
pub fn packed(lines: &[String]) -> String {
    let text = lines.join("\n");
    let mut kept = String::with_capacity(text.len());
    let mut rest = text.as_str();
    let mut parted = false;
    while let Some(letter) = rest.chars().next() {
        let found = literal(rest);
        let length = found.as_ref().map_or_else(|| letter.len_utf8(), |found| found.length);
        match found {
            Some(found) => kept.push_str(&found.text),
            None if letter.is_whitespace() => {}
            None => {
                kept.extend((parted && joins(&kept, letter)).then_some(' '));
                kept.push(letter);
            }
        }
        parted = letter.is_whitespace();
        rest = rest.get(length..).unwrap_or_default();
    }
    kept
}
