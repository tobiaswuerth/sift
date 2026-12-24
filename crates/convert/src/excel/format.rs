mod digits;
mod language;
mod symbol;
mod general;
mod spread;
mod fraction;
mod numeric;
mod dated;
mod pattern;

use self::digits::Digits;
use self::general::general;
use self::numeric::Rendered;
use self::pattern::{Branch, Pattern, branch, filled};
use self::symbol::{Symbol, symbols};
use super::calendar::Epoch;
use crate::fault::ConvertFault;

const MOST_SECTIONS: usize = 4;
const SIGNED_SECTIONS: usize = 3;
const OUT_OF_RANGE: &str = "########";

struct Picked<'c> {
    pattern: Option<&'c Pattern>,
    bare: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Code {
    numbers: Vec<Branch>,
    text: Option<Branch>,
}

impl Code {
    pub(super) fn parse(code: &str) -> Result<Self, ConvertFault> {
        if code.trim().is_empty() {
            return Ok(Self::default());
        }
        let symbols = symbols(code)?;
        let sections: Vec<&[Symbol]> = symbols.split(|symbol| *symbol == Symbol::Break).collect();
        if sections.len() > MOST_SECTIONS {
            return Err(ConvertFault::Refused(format!(
                "the number format `{code}` holds more than {MOST_SECTIONS} sections, which Excel does not write"
            )));
        }
        let fourth = sections.last().filter(|_| sections.len() == MOST_SECTIONS);
        let wordless = |symbol: &Symbol| matches!(symbol, Symbol::Literal(_) | Symbol::Language(_));
        let silent = fourth.filter(|section| section.iter().all(wordless));
        let silent = silent.map(|section| Branch { condition: None, pattern: Pattern::Text(section.to_vec()) });
        let mut numbers: Vec<Branch> = sections.into_iter().map(branch).collect();
        let texted = numbers.len() == MOST_SECTIONS
            || numbers.last().is_some_and(|last| matches!(last.pattern, Pattern::Text(_)));
        let text = if texted { numbers.pop() } else { None };
        Ok(Self { numbers, text: silent.or(text) })
    }

    pub(super) fn number(&self, value: f64, epoch: Epoch) -> String {
        let magnitude = Digits::of(value);
        let picked = self.picked(value);
        let plain = || Rendered { text: general(&magnitude), zero: magnitude.is_zero() };
        let rendered = match picked.pattern {
            Some(Pattern::Date(_)) if value < 0.0 => return OUT_OF_RANGE.to_owned(),
            Some(Pattern::Date(dated)) => {
                return dated.shown(&magnitude, epoch).unwrap_or_else(|| OUT_OF_RANGE.to_owned());
            }
            Some(Pattern::Number(numeric)) => numeric.shown(&magnitude).unwrap_or_else(plain),
            Some(Pattern::General(symbols)) => {
                Rendered { text: filled(symbols, &Symbol::General, &general(&magnitude)), zero: magnitude.is_zero() }
            }
            Some(Pattern::Text(_)) | None => plain(),
        };
        self.signed(value, &picked, rendered, epoch)
    }

    fn signed(&self, value: f64, picked: &Picked<'_>, rendered: Rendered, epoch: Epoch) -> String {
        let below = value < 0.0;
        if !below || picked.bare {
            return rendered.text;
        }
        if rendered.zero {
            return self.number(value.abs(), epoch);
        }
        format!("-{}", rendered.text)
    }

    pub(super) fn text(&self, text: &str) -> String {
        match self.text.as_ref().map(|branch| &branch.pattern) {
            Some(Pattern::Text(symbols)) => filled(symbols, &Symbol::At, text),
            Some(Pattern::Number(_) | Pattern::Date(_) | Pattern::General(_)) | None => text.to_owned(),
        }
    }

    fn picked(&self, value: f64) -> Picked<'_> {
        let Some(first) = self.numbers.first() else { return Picked { pattern: None, bare: false } };
        let second = self.numbers.get(1);
        if first.condition.is_none() && second.is_none_or(|second| second.condition.is_none()) {
            return self.by_sign(value, first);
        }
        self.by_condition(value, first)
    }

    fn by_sign<'c>(&'c self, value: f64, first: &'c Branch) -> Picked<'c> {
        let below = value < 0.0;
        let section = if below {
            self.numbers.get(1)
        } else if value > 0.0 {
            None
        } else {
            self.numbers.get(2)
        };
        Picked { pattern: Some(&section.unwrap_or(first).pattern), bare: below && self.numbers.len() > 1 }
    }

    fn by_condition<'c>(&'c self, value: f64, first: &'c Branch) -> Picked<'c> {
        let holds = |branch: &&Branch| branch.condition.is_some_and(|condition| condition.holds(value));
        let bare = |branch: &Branch| branch.condition.is_some_and(|condition| condition.only_negative());
        let second = self.numbers.get(1);
        if let Some(held) = Some(first).filter(holds).or_else(|| second.filter(holds)) {
            return Picked { pattern: Some(&held.pattern), bare: bare(held) };
        }
        let rest = self.numbers.iter().take(SIGNED_SECTIONS).find(|branch| branch.condition.is_none());
        let alone = second.is_none_or(|second| second.condition.is_none());
        let left = first.condition.is_some_and(|condition| condition.leaves_negative());
        Picked { pattern: rest.map(|rest| &rest.pattern), bare: alone && left }
    }
}
