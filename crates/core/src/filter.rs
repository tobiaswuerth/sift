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
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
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
    let mut reader = Lexed { list: tokens, at: 0, tests: 0, depth: 0 };
    let filter = reader.any()?;
    reader
        .list
        .get(reader.at)
        .map_or_else(|| Ok(filter), |token| Err(Unfiltered(format!("{} was not expected", shown(token)))))
}

const OPERATORS: [&str; 6] = ["=", "!=", "<", "<=", ">", ">="];
const OPERATOR_LETTERS: &str = "<>=!";
const FLOAT_MARKS: &[u8] = b"+-.eE";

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
                let end = rest.find(|letter: char| !OPERATOR_LETTERS.contains(letter)).unwrap_or(rest.len());
                let (written, after) = rest.split_at(end);
                let op = OPERATORS.into_iter().find(|op| *op == written);
                let op =
                    op.ok_or_else(|| Unfiltered(format!("`{written}` is no operator: write =, !=, <, <=, > or >=")))?;
                (Token::Op(op), after)
            }
            _ => {
                let end = rest
                    .find(|letter: char| {
                        letter.is_whitespace() || "()\"'".contains(letter) || OPERATOR_LETTERS.contains(letter)
                    })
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

type Clause = fn(&mut Lexed) -> Result<Filter, Unfiltered>;

struct Lexed {
    list: Vec<Token>,
    at: usize,
    tests: usize,
    depth: usize,
}

impl Lexed {
    fn next(&mut self) -> Option<Token> {
        let token = self.list.get(self.at).cloned();
        self.at = self.at.saturating_add(usize::from(token.is_some()));
        token
    }

    fn keyword(&mut self, wanted: &str) -> bool {
        let found = matches!(self.list.get(self.at), Some(Token::Word(word)) if word.eq_ignore_ascii_case(wanted));
        self.at = self.at.saturating_add(usize::from(found));
        found
    }

    fn joined(&mut self, word: &str, part: Clause, whole: fn(Vec<Filter>) -> Filter) -> Result<Filter, Unfiltered> {
        let mut parts = vec![part(self)?];
        while self.keyword(word) {
            parts.push(part(self)?);
        }
        Ok(if parts.len() == 1 { parts.remove(0) } else { whole(parts) })
    }

    fn any(&mut self) -> Result<Filter, Unfiltered> {
        self.joined("or", Self::all, Filter::Any)
    }

    fn all(&mut self) -> Result<Filter, Unfiltered> {
        self.joined("and", Self::not, Filter::All)
    }

    fn deeper(&mut self) -> Result<(), Unfiltered> {
        self.depth = self.depth.saturating_add(1);
        if self.depth > MOST_DEPTH {
            return Err(Unfiltered(format!("it nests more than {MOST_DEPTH} levels deep")));
        }
        Ok(())
    }

    fn not(&mut self) -> Result<Filter, Unfiltered> {
        if self.keyword("not") {
            self.deeper()?;
            let inner = self.not()?;
            self.depth = self.depth.saturating_sub(1);
            return Ok(Filter::Not(Box::new(inner)));
        }
        match self.next() {
            Some(Token::Open) => {
                self.deeper()?;
                let inner = self.any()?;
                self.depth = self.depth.saturating_sub(1);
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
        self.tests = self.tests.saturating_add(1);
        if self.tests > MOST_TESTS {
            return Err(Unfiltered(format!("it holds more than {MOST_TESTS} tests")));
        }
        let Some(Token::Op(op)) = self.list.get(self.at).cloned() else { return Ok(Filter::Has(key)) };
        self.at = self.at.saturating_add(1);
        let Some(Token::Word(value) | Token::Quoted(value)) = self.next() else {
            return Err(Unfiltered(format!("`{key} {op}` lacks a value")));
        };
        let test = |kind| Filter::Test { key: key.clone(), op: kind, value: folded(value.trim()) };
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

#[must_use]
pub fn passes(op: Op, held: &str, wanted: &str) -> bool {
    let order = ordered(held, wanted);
    match op {
        Op::Is if wanted.contains('*') => globbed(held, wanted),
        Op::Is => order == Some(Ordering::Equal),
        Op::Below => order == Some(Ordering::Less),
        Op::AtMost => matches!(order, Some(Ordering::Less | Ordering::Equal)),
        Op::Above => order == Some(Ordering::Greater),
        Op::AtLeast => matches!(order, Some(Ordering::Greater | Ordering::Equal)),
    }
}

struct Decimal<'a> {
    negative: bool,
    whole: &'a str,
    fraction: &'a str,
}

fn decimal(text: &str) -> Option<Decimal<'_>> {
    let (negative, digits) =
        text.strip_prefix('-').map_or_else(|| (false, text.strip_prefix('+').unwrap_or(text)), |rest| (true, rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let plain = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !plain(whole) || !plain(fraction) {
        return None;
    }
    let (whole, fraction) = (whole.trim_start_matches('0'), fraction.trim_end_matches('0'));
    let zero = whole.is_empty() && fraction.is_empty();
    Some(Decimal { negative: negative && !zero, whole, fraction })
}

fn compared(held: &Decimal<'_>, wanted: &Decimal<'_>) -> Ordering {
    let size = held.whole.len().cmp(&wanted.whole.len());
    let magnitude = size.then_with(|| held.whole.cmp(wanted.whole)).then_with(|| held.fraction.cmp(wanted.fraction));
    match (held.negative, wanted.negative) {
        (false, false) => magnitude,
        (true, true) => magnitude.reverse(),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
    }
}

fn ordered(held: &str, wanted: &str) -> Option<Ordering> {
    if let (Some(held), Some(wanted)) = (decimal(held), decimal(wanted)) {
        return Some(compared(&held, &wanted));
    }
    match (float(held), float(wanted)) {
        (Some(Ok(held)), Some(Ok(wanted))) => held.partial_cmp(&wanted),
        _ if dated(wanted) => Some(held.get(..wanted.len()).unwrap_or(held).cmp(wanted)),
        _ => Some(held.cmp(wanted)),
    }
}

fn float(text: &str) -> Option<Result<f64, std::num::ParseFloatError>> {
    let written = text.bytes().all(|byte| byte.is_ascii_digit() || FLOAT_MARKS.contains(&byte));
    written.then(|| text.parse::<f64>())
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
            Some(found) => rest = rest.get(found.saturating_add(piece.len())..).unwrap_or_default(),
            None => return false,
        }
    }
    rest.ends_with(last)
}
