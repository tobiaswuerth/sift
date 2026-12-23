use std::cmp::Ordering;
use std::fmt;

use crate::fields::{CLOCK_MARK, DAY_MARK, DateParts, dated, normalised};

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
pub enum Operand {
    Written(String),
    Quoted(String),
}

impl Operand {
    #[must_use]
    pub fn exact(&self) -> Option<&str> {
        match self {
            Self::Written(text) if text.contains('*') || numeric(text) || dated(text).is_some() => None,
            Self::Written(text) | Self::Quoted(text) => Some(text),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    Has(String),
    Test { key: String, op: Op, value: Operand },
    Marked,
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
                let quote = quote(rest, first)?;
                (Token::Quoted(quote.text), quote.after)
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

struct Unquoted<'a> {
    text: String,
    after: &'a str,
}

fn quote(rest: &str, mark: char) -> Result<Unquoted<'_>, Unfiltered> {
    let inner = rest.get(mark.len_utf8()..).unwrap_or_default();
    let mut text = String::new();
    let mut letters = inner.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        if letter != mark {
            text.push(letter);
        } else if letters.next_if(|(_, next)| *next == mark).is_some() {
            text.push(mark);
        } else {
            let after = inner.get(at.saturating_add(mark.len_utf8())..).unwrap_or_default();
            return Ok(Unquoted { text, after });
        }
    }
    Err(Unfiltered("a quote is not closed".to_owned()))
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
            Some(first) => self.test(first),
            None => Err(Unfiltered("it ends where a test was expected".to_owned())),
        }
    }

    fn test(&mut self, first: Token) -> Result<Filter, Unfiltered> {
        let word = |wanted: &str| matches!(&first, Token::Word(word) if word.eq_ignore_ascii_case(wanted));
        if word("marked") {
            return self.count().map(|()| Filter::Marked);
        }
        match first {
            Token::Word(key) if !word("and") && !word("or") => self.tested(key),
            Token::Quoted(key) if !key.trim().is_empty() => self.tested(key),
            other @ (Token::Word(_) | Token::Quoted(_) | Token::Op(_) | Token::Open | Token::Close) => {
                Err(Unfiltered(format!("{} cannot start a test: name a field", shown(&other))))
            }
        }
    }

    fn count(&mut self) -> Result<(), Unfiltered> {
        self.tests = self.tests.saturating_add(1);
        if self.tests > MOST_TESTS {
            return Err(Unfiltered(format!("it holds more than {MOST_TESTS} tests")));
        }
        Ok(())
    }

    fn tested(&mut self, key: String) -> Result<Filter, Unfiltered> {
        self.count()?;
        let Some(Token::Op(op)) = self.list.get(self.at).cloned() else { return Ok(Filter::Has(key)) };
        self.at = self.at.saturating_add(1);
        let wanted = match self.next() {
            Some(Token::Word(value)) => Operand::Written(normalised(&value)),
            Some(Token::Quoted(value)) => Operand::Quoted(normalised(&value)),
            _ => return Err(Unfiltered(format!("`{key} {op}` lacks a value"))),
        };
        let test = |kind| Filter::Test { key: key.clone(), op: kind, value: wanted.clone() };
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ValueKind {
    Decimal,
    Float,
    Date,
    Text,
}

#[must_use]
pub fn value_kind(value: &str) -> ValueKind {
    if decimal(value).is_some() {
        ValueKind::Decimal
    } else if matches!(float(value), Some(Ok(_))) {
        ValueKind::Float
    } else if dated(value).is_some() {
        ValueKind::Date
    } else {
        ValueKind::Text
    }
}

#[must_use]
pub fn value_order(held: &str, wanted: &str) -> Option<Ordering> {
    ordered(held, wanted)
}

#[must_use]
pub fn value_sorting(one: &str, other: &str) -> Ordering {
    let kinds = value_kind(one).cmp(&value_kind(other));
    kinds.then_with(|| match (dated(one), dated(other)) {
        (Some(own), Some(second)) => {
            by_every_part(own.day, second.day, DAY_MARK).then_with(|| by_every_part(own.time, second.time, CLOCK_MARK))
        }
        _ => ordered(one, other).unwrap_or(Ordering::Equal),
    })
}

#[must_use]
pub fn passes(op: Op, held: &str, wanted: &Operand) -> bool {
    let order = match wanted {
        Operand::Written(pattern) if op == Op::Is && pattern.contains('*') => return globbed(held, pattern),
        Operand::Written(written) => ordered(held, written),
        Operand::Quoted(text) => Some(held.cmp(text.as_str())),
    };
    match op {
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
    if let (Some(Ok(held)), Some(Ok(wanted))) = (float(held), float(wanted)) {
        return held.partial_cmp(&wanted);
    }
    match (dated(held), dated(wanted)) {
        (Some(own), Some(sought)) => Some(by_moment(own, sought)),
        (None, None) if !numeric(held) && !numeric(wanted) => Some(held.cmp(wanted)),
        _ => None,
    }
}

fn by_moment(own: DateParts<'_>, sought: DateParts<'_>) -> Ordering {
    if sought.time.is_empty() {
        return by_parts(own.day, sought.day, DAY_MARK);
    }
    by_every_part(own.day, sought.day, DAY_MARK).then_with(|| by_parts(own.time, sought.time, CLOCK_MARK))
}

#[must_use]
pub fn numeric(text: &str) -> bool {
    decimal(text).is_some() || matches!(float(text), Some(Ok(_)))
}

fn by_parts(held: &str, wanted: &str, mark: char) -> Ordering {
    let mut parts = held.split(mark);
    for sought in wanted.split(mark) {
        let own = parts.next().unwrap_or_default();
        let (own, sought) = (own.trim_start_matches('0'), sought.trim_start_matches('0'));
        let order = own.len().cmp(&sought.len()).then_with(|| own.cmp(sought));
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

fn by_every_part(one: &str, other: &str, mark: char) -> Ordering {
    by_parts(one, other, mark).then_with(|| by_parts(other, one, mark).reverse())
}

fn float(text: &str) -> Option<Result<f64, std::num::ParseFloatError>> {
    let written = text.bytes().all(|byte| byte.is_ascii_digit() || FLOAT_MARKS.contains(&byte));
    written.then(|| text.parse::<f64>())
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
