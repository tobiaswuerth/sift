use crate::cursor::Cursor;
use crate::drafts::{Draft, Quoting};

const ESCAPED: &[char] = &[' ', '"', '\'', '$', '`', ';', '|', '&', '(', ')', '<', '>', '#', '{', '}', '!'];
const ESCAPED_WITHIN: &[char] = &['"', '\\', '$', '`'];
const CODED: &[char] = &['x', 'u', 'U', 'c', '0', '1', '2', '3', '4', '5', '6', '7'];
const CURLED_DOUBLE: &[char] = &['\u{201c}', '\u{201d}', '\u{201e}'];
const CURLED_SINGLE: &[char] = &['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];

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
    Remark,
    Coded,
    Mark(char),
}

#[must_use]
pub fn straightened(tongue: Tongue, letter: char) -> char {
    match letter {
        _ if tongue == Tongue::Posix => letter,
        _ if CURLED_DOUBLE.contains(&letter) => '"',
        _ if CURLED_SINGLE.contains(&letter) => '\'',
        _ => letter,
    }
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
        (Quoting::Escaping, '\\') if cursor.rest.starts_with(CODED) => Sign::Coded,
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

fn remarks(tongue: Tongue, cursor: &mut Cursor<'_>) -> bool {
    tongue == Tongue::PowerShell && cursor.took("#")
}

#[must_use]
pub fn plain_sign(tongue: Tongue, draft: &Draft, letter: char, cursor: &mut Cursor<'_>) -> Sign {
    match letter {
        '"' | '\'' => Sign::Quote(letter),
        '\\' if tongue == Tongue::Posix => backslash(cursor),
        '`' => Sign::Tick,
        '#' if !draft.begun => Sign::Comment,
        '<' if remarks(tongue, cursor) => Sign::Remark,
        '$' => dollar(tongue, cursor),
        _ => Sign::Mark(letter),
    }
}
