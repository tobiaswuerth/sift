use std::cmp::Ordering;
use std::iter::Peekable;
use std::str::Chars;

use super::language::DateWords;
use crate::fault::ConvertFault;

const GENERAL_REST: &str = "eneral";
const DATED: [char; 5] = ['y', 'm', 'd', 'h', 's'];
const ELAPSED: [char; 3] = ['h', 'm', 's'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Placeholder {
    Zero,
    Hash,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operator {
    Equal,
    Unequal,
    Less,
    AtMost,
    Greater,
    AtLeast,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Condition {
    operator: Operator,
    bound: f64,
}

impl Condition {
    pub(super) fn holds(&self, value: f64) -> bool {
        let Some(order) = value.partial_cmp(&self.bound) else { return false };
        match self.operator {
            Operator::Equal => order == Ordering::Equal,
            Operator::Unequal => order != Ordering::Equal,
            Operator::Less => order == Ordering::Less,
            Operator::AtMost => order != Ordering::Greater,
            Operator::Greater => order == Ordering::Greater,
            Operator::AtLeast => order != Ordering::Less,
        }
    }

    pub(super) fn only_negative(&self) -> bool {
        match self.operator {
            Operator::Less => self.bound <= 0.0,
            Operator::AtMost => self.bound < 0.0,
            Operator::Equal | Operator::Unequal | Operator::Greater | Operator::AtLeast => false,
        }
    }

    pub(super) fn leaves_negative(&self) -> bool {
        self.bound <= 0.0 && !matches!(self.operator, Operator::Equal | Operator::Unequal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Halves {
    pub(super) morning: &'static str,
    pub(super) evening: &'static str,
}

struct Meridiem {
    rest: &'static str,
    upper: Halves,
    lower: Halves,
}

const MERIDIEMS: [Meridiem; 2] = [
    Meridiem {
        rest: "m/pm",
        upper: Halves { morning: "AM", evening: "PM" },
        lower: Halves { morning: "am", evening: "pm" },
    },
    Meridiem { rest: "/p", upper: Halves { morning: "A", evening: "P" }, lower: Halves { morning: "a", evening: "p" } },
];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Symbol {
    Literal(String),
    Digit(Placeholder),
    Point,
    Comma,
    Percent,
    Slash,
    At,
    General,
    Exponent { letter: char, plus: bool },
    Letters { letter: char, count: usize },
    Meridiem(Halves),
    Elapsed { letter: char, count: usize },
    Condition(Condition),
    Language(&'static DateWords),
    Break,
}

struct Single {
    letter: char,
    symbol: Symbol,
}

const SINGLES: &[Single] = &[
    Single { letter: ';', symbol: Symbol::Break },
    Single { letter: '0', symbol: Symbol::Digit(Placeholder::Zero) },
    Single { letter: '#', symbol: Symbol::Digit(Placeholder::Hash) },
    Single { letter: '?', symbol: Symbol::Digit(Placeholder::Question) },
    Single { letter: '.', symbol: Symbol::Point },
    Single { letter: ',', symbol: Symbol::Comma },
    Single { letter: '%', symbol: Symbol::Percent },
    Single { letter: '/', symbol: Symbol::Slash },
    Single { letter: '@', symbol: Symbol::At },
];

struct Comparison {
    written: &'static str,
    operator: Operator,
}

const COMPARISONS: &[Comparison] = &[
    Comparison { written: "<=", operator: Operator::AtMost },
    Comparison { written: ">=", operator: Operator::AtLeast },
    Comparison { written: "<>", operator: Operator::Unequal },
    Comparison { written: "<", operator: Operator::Less },
    Comparison { written: ">", operator: Operator::Greater },
    Comparison { written: "=", operator: Operator::Equal },
];

pub(super) fn symbols(code: &str) -> Result<Vec<Symbol>, ConvertFault> {
    let mut rest = code.chars().peekable();
    let mut found = Vec::new();
    while let Some(letter) = rest.next() {
        found.extend(symbol(letter, &mut rest)?);
    }
    Ok(found)
}

fn symbol(letter: char, rest: &mut Peekable<Chars<'_>>) -> Result<Option<Symbol>, ConvertFault> {
    if let Some(single) = SINGLES.iter().find(|single| single.letter == letter) {
        return Ok(Some(single.symbol.clone()));
    }
    let found = match letter {
        '"' => Some(Symbol::Literal(rest.by_ref().take_while(|next| *next != '"').collect())),
        '\\' => rest.next().map(|next| Symbol::Literal(next.to_string())),
        '_' => rest.next().map(|_| Symbol::Literal(" ".to_owned())),
        '*' => rest.next().and(None),
        '[' => return bracketed(&rest.by_ref().take_while(|next| *next != ']').collect::<String>()),
        other => Some(worded(other, rest)),
    };
    Ok(found)
}

fn worded(letter: char, rest: &mut Peekable<Chars<'_>>) -> Symbol {
    let lowered = letter.to_ascii_lowercase();
    match lowered {
        'e' => rest
            .next_if(|next| matches!(next, '+' | '-'))
            .map_or_else(|| Symbol::Literal(letter.to_string()), |sign| Symbol::Exponent { letter, plus: sign == '+' }),
        'a' => meridiem(letter, rest),
        'g' if ahead(rest, GENERAL_REST) => Symbol::General,
        dated if DATED.contains(&dated) => {
            let mut count = 1_usize;
            while rest.next_if(|next| next.to_ascii_lowercase() == dated).is_some() {
                count = count.saturating_add(1);
            }
            Symbol::Letters { letter: dated, count }
        }
        _ => Symbol::Literal(letter.to_string()),
    }
}

fn meridiem(letter: char, rest: &mut Peekable<Chars<'_>>) -> Symbol {
    let Some(found) = MERIDIEMS.iter().find(|meridiem| ahead(rest, meridiem.rest)) else {
        return Symbol::Literal(letter.to_string());
    };
    Symbol::Meridiem(if letter.is_ascii_lowercase() { found.lower } else { found.upper })
}

fn ahead(rest: &mut Peekable<Chars<'_>>, word: &str) -> bool {
    let length = word.chars().count();
    let seen: String = rest.clone().take(length).collect();
    let found = seen.eq_ignore_ascii_case(word);
    if found {
        rest.by_ref().take(length).for_each(drop);
    }
    found
}

fn bracketed(content: &str) -> Result<Option<Symbol>, ConvertFault> {
    let lowered = content.to_ascii_lowercase();
    let mut letters = lowered.chars();
    if let Some(first) = letters.next().filter(|first| ELAPSED.contains(first))
        && letters.all(|letter| letter == first)
    {
        return Ok(Some(Symbol::Elapsed { letter: first, count: lowered.len() }));
    }
    if let Some(currency) = content.strip_prefix('$') {
        let (shown, language) = currency.split_once('-').unwrap_or((currency, ""));
        if shown.is_empty() {
            return Ok(DateWords::named(language).map(Symbol::Language));
        }
        return Ok(Some(Symbol::Literal(shown.to_owned())));
    }
    let comparison = COMPARISONS.iter().find(|comparison| content.starts_with(comparison.written));
    comparison.map(|comparison| condition(content, comparison).map(Symbol::Condition)).transpose()
}

fn condition(content: &str, comparison: &Comparison) -> Result<Condition, ConvertFault> {
    let written = content.get(comparison.written.len()..).unwrap_or_default().trim();
    let bound = written.parse::<f64>().map_err(|error| {
        ConvertFault::Refused(format!(
            "a number format names the condition `[{content}]`, which the converter cannot read: {error}"
        ))
    })?;
    Ok(Condition { operator: comparison.operator, bound })
}
