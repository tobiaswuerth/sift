use std::fmt;

use crate::words::{MOST_REPEATED, clipped, seen};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfiltered(pub String);

impl fmt::Display for Unfiltered {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the filter cannot be read: {}; write e.g. year >= 2024 and type = \"note\"", self.0)
    }
}

impl std::error::Error for Unfiltered {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Token {
    Word(String),
    Quoted(String),
    Op(&'static str),
    Open,
    Close,
}

struct Quoting {
    opens: char,
    closes: &'static str,
}

const QUOTINGS: [Quoting; 9] = [
    Quoting { opens: '"', closes: "\"" },
    Quoting { opens: '\'', closes: "'" },
    Quoting { opens: '\u{201c}', closes: "\u{201d}" },
    Quoting { opens: '\u{201d}', closes: "\u{201d}" },
    Quoting { opens: '\u{201e}', closes: "\u{201c}\u{201d}" },
    Quoting { opens: '\u{2018}', closes: "\u{2019}" },
    Quoting { opens: '\u{201a}', closes: "\u{2018}\u{2019}" },
    Quoting { opens: '\u{ab}', closes: "\u{bb}" },
    Quoting { opens: '\u{bb}', closes: "\u{ab}" },
];
const OPERATORS: [&str; 6] = ["=", "!=", "<", "<=", ">", ">="];
const OPERATOR_LETTERS: &str = "<>=!";
const WORD_ENDS: &str = "()\"<>=!";

struct Lexeme<'a> {
    token: Token,
    after: &'a str,
}

pub(crate) fn tokens(text: &str) -> Result<Vec<Token>, Unfiltered> {
    let text = seen(text);
    let mut tokens = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let Lexeme { token, after } = lexeme(rest, first)?;
        tokens.push(token);
        rest = after.trim_start();
    }
    Ok(tokens)
}

fn lexeme(rest: &str, first: char) -> Result<Lexeme<'_>, Unfiltered> {
    let beyond = rest.get(first.len_utf8()..).unwrap_or_default();
    if let Some(quoting) = QUOTINGS.iter().find(|quoting| quoting.opens == first) {
        return quoted(beyond, quoting.closes);
    }
    match first {
        '(' => Ok(Lexeme { token: Token::Open, after: beyond }),
        ')' => Ok(Lexeme { token: Token::Close, after: beyond }),
        '<' | '>' | '=' | '!' => operator(rest),
        _ => {
            let ends = |letter: char| letter.is_whitespace() || WORD_ENDS.contains(letter);
            let (word, after) = rest.split_at(rest.find(ends).unwrap_or(rest.len()));
            Ok(Lexeme { token: Token::Word(word.to_owned()), after })
        }
    }
}

fn operator(rest: &str) -> Result<Lexeme<'_>, Unfiltered> {
    let end = rest.find(|letter: char| !OPERATOR_LETTERS.contains(letter)).unwrap_or(rest.len());
    let (written, after) = rest.split_at(end);
    let Some(known) = OPERATORS.into_iter().find(|op| *op == written) else {
        let advice = "is no operator: write =, !=, <, <=, > or >=";
        return Err(Unfiltered(format!("`{}` {advice}", clipped(written, MOST_REPEATED))));
    };
    Ok(Lexeme { token: Token::Op(known), after })
}

fn quoted<'a>(inner: &'a str, closes: &str) -> Result<Lexeme<'a>, Unfiltered> {
    let mut text = String::new();
    let mut letters = inner.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        if closes.contains(letter) && letters.next_if(|(_, next)| *next == letter).is_none() {
            let after = inner.get(at.saturating_add(letter.len_utf8())..).unwrap_or_default();
            return Ok(Lexeme { token: Token::Quoted(text), after });
        }
        text.push(letter);
    }
    Err(Unfiltered("a quote is not closed".to_owned()))
}

pub(crate) fn shown(token: &Token) -> String {
    match token {
        Token::Word(word) => format!("`{}`", clipped(word, MOST_REPEATED)),
        Token::Quoted(quoted) => format!("\"{}\"", clipped(quoted, MOST_REPEATED)),
        Token::Op(op) => format!("`{op}`"),
        Token::Open => "`(`".to_owned(),
        Token::Close => "`)`".to_owned(),
    }
}
