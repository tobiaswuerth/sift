use std::cmp::Ordering;
use std::fmt;

use crate::words::folded;

const MOST_TESTS: usize = 32;
const MOST_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Is,
    Below,
    AtMost,
    Above,
    AtLeast,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    Has(String),
    Test { key: String, op: Op, value: String },
    All(Vec<Filter>),
    Any(Vec<Filter>),
    Not(Box<Filter>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfiltered(pub String);

impl fmt::Display for Unfiltered {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the filter cannot be read: {}; write e.g. year >= 2024 and type = \"note\"", self.0)
    }
}

impl std::error::Error for Unfiltered {}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Quoted(String),
    Op(&'static str),
    Open,
    Close,
}

pub fn filter(text: &str) -> Result<Filter, Unfiltered> {
    let tokens = tokens(text)?;
    let mut reader = Tokens { list: tokens, at: 0, tests: 0, depth: 0 };
    let filter = reader.any()?;
    match reader.list.get(reader.at) {
        None => Ok(filter),
        Some(token) => Err(Unfiltered(format!("{} was not expected", shown(token)))),
    }
}

fn tokens(text: &str) -> Result<Vec<Token>, Unfiltered> {
    let mut tokens = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let (token, after) = match first {
            '(' => (Token::Open, rest.get(1..).unwrap_or_default()),
            ')' => (Token::Close, rest.get(1..).unwrap_or_default()),
            '"' | '\'' => {
                let (quoted, after) = rest
                    .get(1..)
                    .unwrap_or_default()
                    .split_once(first)
                    .ok_or_else(|| Unfiltered("a quote is not closed".to_owned()))?;
                (Token::Quoted(quoted.to_owned()), after)
            }
            '<' | '>' | '=' | '!' => {
                let op = ["<=", ">=", "!=", "<", ">", "="].into_iter().find(|op| rest.starts_with(op));
                let op = op.ok_or_else(|| Unfiltered("a lone ! is no operator: write !=".to_owned()))?;
                (Token::Op(op), rest.get(op.len()..).unwrap_or_default())
            }
            _ => {
                let end = rest
                    .find(|letter: char| letter.is_whitespace() || "()<>=!\"'".contains(letter))
                    .unwrap_or(rest.len());
                let (word, after) = rest.split_at(end);
                (Token::Word(word.to_owned()), after)
            }
        };
        tokens.push(token);
        rest = after.trim_start();
    }
    Ok(tokens)
}

fn shown(token: &Token) -> String {
    match token {
        Token::Word(word) => format!("`{word}`"),
        Token::Quoted(quoted) => format!("\"{quoted}\""),
        Token::Op(op) => format!("`{op}`"),
        Token::Open => "`(`".to_owned(),
        Token::Close => "`)`".to_owned(),
    }
}

struct Tokens {
    list: Vec<Token>,
    at: usize,
    tests: usize,
    depth: usize,
}

impl Tokens {
    fn next(&mut self) -> Option<Token> {
        let token = self.list.get(self.at).cloned();
        self.at += usize::from(token.is_some());
        token
    }

    fn keyword(&mut self, wanted: &str) -> bool {
        let found = matches!(self.list.get(self.at), Some(Token::Word(word)) if word.eq_ignore_ascii_case(wanted));
        self.at += usize::from(found);
        found
    }

    fn any(&mut self) -> Result<Filter, Unfiltered> {
        let mut any = vec![self.all()?];
        while self.keyword("or") {
            any.push(self.all()?);
        }
        Ok(if any.len() == 1 { any.remove(0) } else { Filter::Any(any) })
    }

    fn all(&mut self) -> Result<Filter, Unfiltered> {
        let mut all = vec![self.not()?];
        while self.keyword("and") {
            all.push(self.not()?);
        }
        Ok(if all.len() == 1 { all.remove(0) } else { Filter::All(all) })
    }

    fn deeper(&mut self) -> Result<(), Unfiltered> {
        self.depth += 1;
        if self.depth > MOST_DEPTH {
            return Err(Unfiltered(format!("it nests more than {MOST_DEPTH} levels deep")));
        }
        Ok(())
    }

    fn not(&mut self) -> Result<Filter, Unfiltered> {
        if self.keyword("not") {
            self.deeper()?;
            let inner = self.not()?;
            self.depth -= 1;
            return Ok(Filter::Not(Box::new(inner)));
        }
        match self.next() {
            Some(Token::Open) => {
                self.deeper()?;
                let inner = self.any()?;
                self.depth -= 1;
                match self.next() {
                    Some(Token::Close) => Ok(inner),
                    _ => Err(Unfiltered("a parenthesis is not closed".to_owned())),
                }
            }
            Some(Token::Word(key)) if ["and", "or"].iter().any(|word| key.eq_ignore_ascii_case(word)) => {
                Err(Unfiltered(format!("`{key}` cannot start a test: name a field")))
            }
            Some(Token::Word(key)) => self.test(key),
            Some(token) => Err(Unfiltered(format!("{} cannot start a test: name a field", shown(&token)))),
            None => Err(Unfiltered("it ends where a test was expected".to_owned())),
        }
    }

    fn test(&mut self, key: String) -> Result<Filter, Unfiltered> {
        self.tests += 1;
        if self.tests > MOST_TESTS {
            return Err(Unfiltered(format!("it holds more than {MOST_TESTS} tests")));
        }
        let Some(Token::Op(op)) = self.list.get(self.at).cloned() else { return Ok(Filter::Has(key)) };
        self.at += 1;
        let Some(Token::Word(value) | Token::Quoted(value)) = self.next() else {
            return Err(Unfiltered(format!("`{key} {op}` lacks a value")));
        };
        let test = |op| Filter::Test { key: key.clone(), op, value: folded(value.trim()) };
        Ok(match op {
            "=" => test(Op::Is),
            "!=" => Filter::Not(Box::new(test(Op::Is))),
            "<" => test(Op::Below),
            "<=" => test(Op::AtMost),
            ">" => test(Op::Above),
            _ => test(Op::AtLeast),
        })
    }
}

/// Whether a stored value passes a test against the wanted value: numbers compare as numbers; other values compare
/// as text, a date or other text of digits and dashes at the precision the wanted value gives; `*` in a wanted value
/// matches any run of letters.
#[must_use]
pub fn passes(op: Op, held: &str, wanted: &str) -> bool {
    let order = match (held.parse::<f64>(), wanted.parse::<f64>()) {
        (Ok(held), Ok(wanted)) => held.partial_cmp(&wanted),
        _ if dated(wanted) => Some(held.get(..wanted.len()).unwrap_or(held).cmp(wanted)),
        _ => Some(held.cmp(wanted)),
    };
    match op {
        Op::Is if wanted.contains('*') => globbed(held, wanted),
        Op::Is => order == Some(Ordering::Equal),
        Op::Below => order == Some(Ordering::Less),
        Op::AtMost => matches!(order, Some(Ordering::Less | Ordering::Equal)),
        Op::Above => order == Some(Ordering::Greater),
        Op::AtLeast => matches!(order, Some(Ordering::Greater | Ordering::Equal)),
    }
}

fn dated(value: &str) -> bool {
    value.starts_with(|letter: char| letter.is_ascii_digit())
        && value.chars().all(|letter| letter.is_ascii_digit() || letter == '-')
}

fn globbed(held: &str, pattern: &str) -> bool {
    let mut pieces = pattern.split('*');
    let first = pieces.next().unwrap_or_default();
    let Some(mut rest) = held.strip_prefix(first) else { return false };
    let pieces: Vec<&str> = pieces.collect();
    let Some((last, middle)) = pieces.split_last() else { return rest.is_empty() };
    for piece in middle {
        match rest.find(piece) {
            Some(found) => rest = rest.get(found + piece.len()..).unwrap_or_default(),
            None => return false,
        }
    }
    rest.ends_with(last)
}
