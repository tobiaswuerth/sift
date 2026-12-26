use crate::cursor::Cursor;
use crate::drafts::{Draft, Quoting};

const ESCAPED: &[char] = &[' ', '"', '\'', '$', '`', ';', '|', '&', '(', ')', '<', '>', '#', '{', '}', '!'];
const ESCAPED_WITHIN: &[char] = &['"', '\\', '$', '`'];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tongue {
    Posix,
    PowerShell,
}

#[derive(Clone, Copy)]
pub enum Sign {
    Letter(char),
    Escape,
    Backslashes,
    Continued,
    Quote(char),
    Escaping,
    Unquote,
    Substitution,
    Tick,
    Comment,
    Mark(char),
}

fn closing(tongue: Tongue, mark: char, cursor: &Cursor<'_>) -> Sign {
    if tongue == Tongue::PowerShell && cursor.rest.starts_with(mark) { Sign::Escape } else { Sign::Unquote }
}

fn open_sign(tongue: Tongue, letter: char, cursor: &mut Cursor<'_>) -> Sign {
    let escapes = tongue == Tongue::Posix && cursor.rest.starts_with(ESCAPED_WITHIN);
    match letter {
        '"' => closing(tongue, letter, cursor),
        '\\' if escapes => Sign::Escape,
        '`' => Sign::Tick,
        '$' if cursor.took("(") => Sign::Substitution,
        _ => Sign::Letter(letter),
    }
}

#[must_use]
pub fn quoted_sign(tongue: Tongue, quoting: Quoting, letter: char, cursor: &mut Cursor<'_>) -> Sign {
    match (quoting, letter) {
        (Quoting::Open, _) => open_sign(tongue, letter, cursor),
        (Quoting::Literal, '\'') => closing(tongue, letter, cursor),
        (Quoting::Escaping, '\'') => Sign::Unquote,
        (Quoting::Escaping, '\\') => Sign::Escape,
        (Quoting::Literal | Quoting::Escaping, _) => Sign::Letter(letter),
    }
}

fn backslash(cursor: &mut Cursor<'_>) -> Sign {
    if cursor.continued() {
        Sign::Continued
    } else if cursor.took("\\") {
        Sign::Backslashes
    } else if cursor.rest.starts_with(ESCAPED) {
        Sign::Escape
    } else {
        Sign::Letter('\\')
    }
}

fn dollar(tongue: Tongue, cursor: &mut Cursor<'_>) -> Sign {
    if cursor.took("(") {
        Sign::Substitution
    } else if tongue == Tongue::Posix && cursor.took("'") {
        Sign::Escaping
    } else {
        Sign::Mark('$')
    }
}

#[must_use]
pub fn plain_sign(tongue: Tongue, draft: &Draft, letter: char, cursor: &mut Cursor<'_>) -> Sign {
    match letter {
        '"' | '\'' => Sign::Quote(letter),
        '\\' if tongue == Tongue::Posix => backslash(cursor),
        '`' => Sign::Tick,
        '#' if !draft.begun => Sign::Comment,
        '$' => dollar(tongue, cursor),
        _ => Sign::Mark(letter),
    }
}
