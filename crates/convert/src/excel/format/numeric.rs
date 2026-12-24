use std::vec::IntoIter;

use super::digits::Digits;
use super::fraction::{fixed, largest, nearest};
use super::spread::{Grouping, aligned_left, aligned_right};
use super::symbol::{Placeholder, Symbol};
use crate::excel::reference::RADIX;

const PERCENT_PLACES: i32 = 2;
const THOUSAND_PLACES: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stretch {
    Whole,
    Fraction,
    Power,
    Top,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
enum Printed {
    Literal(String),
    Slot { stretch: Stretch, holder: Placeholder },
    Point,
    Power { letter: char, plus: bool },
    Bar,
    Denominator(u128),
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Holders {
    whole: Vec<Placeholder>,
    fraction: Vec<Placeholder>,
    power: Vec<Placeholder>,
    top: Vec<Placeholder>,
    bottom: Vec<Placeholder>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Numeric {
    items: Vec<Printed>,
    holders: Holders,
    grouping: Grouping,
    shift: i32,
    bottom: Option<u128>,
}

pub(super) struct Rendered {
    pub(super) text: String,
    pub(super) zero: bool,
}

#[derive(Default)]
struct Filling {
    whole: String,
    fraction: String,
    power: String,
    top: String,
    bottom: String,
    below: bool,
    hidden: bool,
}

struct Slots {
    whole: IntoIter<String>,
    fraction: IntoIter<String>,
    power: IntoIter<String>,
    top: IntoIter<String>,
    bottom: IntoIter<String>,
}

struct Visit<'s> {
    symbol: &'s Symbol,
    stretch: Stretch,
    before: Stretch,
    bar: Option<usize>,
}

impl Visit<'_> {
    fn begins(&self, before: Stretch, stretch: Stretch) -> bool {
        self.before == before && self.stretch == stretch
    }
}

struct Divisor {
    value: u128,
    start: usize,
    end: usize,
}

impl Holders {
    fn of(items: &[Printed]) -> Self {
        let mut holders = Self::default();
        for item in items {
            if let Printed::Slot { stretch, holder } = item {
                holders.of_stretch(*stretch).push(*holder);
            }
        }
        holders
    }

    const fn of_stretch(&mut self, stretch: Stretch) -> &mut Vec<Placeholder> {
        match stretch {
            Stretch::Whole => &mut self.whole,
            Stretch::Fraction => &mut self.fraction,
            Stretch::Power => &mut self.power,
            Stretch::Top => &mut self.top,
            Stretch::Bottom => &mut self.bottom,
        }
    }
}

impl Slots {
    fn next(&mut self, stretch: Stretch) -> String {
        let texts = match stretch {
            Stretch::Whole => &mut self.whole,
            Stretch::Fraction => &mut self.fraction,
            Stretch::Power => &mut self.power,
            Stretch::Top => &mut self.top,
            Stretch::Bottom => &mut self.bottom,
        };
        texts.next().unwrap_or_default()
    }
}

impl Numeric {
    pub(super) fn shown(&self, magnitude: &Digits) -> Option<Rendered> {
        let value = magnitude.shifted(self.shift);
        let powered = self.items.iter().any(|item| matches!(item, Printed::Power { .. }));
        let filling = if !self.holders.top.is_empty() {
            self.fractional(&value)?
        } else if powered {
            self.scientific(&value)
        } else {
            self.plain(&value)
        };
        let mixed = !self.holders.top.is_empty() && !self.holders.whole.is_empty();
        let nothing = |figures: &&String| figures.chars().all(|figure| figure == '0');
        let zero = !mixed && [&filling.whole, &filling.fraction, &filling.top].iter().all(nothing);
        Some(Rendered { text: self.laid(&filling), zero })
    }

    fn plain(&self, value: &Digits) -> Filling {
        let rounded = value.rounded(count(&self.holders.fraction));
        Filling { whole: rounded.whole(), fraction: rounded.fraction(), ..Filling::default() }
    }

    fn scientific(&self, value: &Digits) -> Filling {
        let holders = &self.holders.whole;
        let width = count(holders).max(1);
        let engineering = holders.len() > 1 && holders.iter().any(|holder| *holder != Placeholder::Zero);
        let places = count(&self.holders.fraction);
        let exponent = value.exponent();
        let mut chosen = match (value.is_zero(), engineering) {
            (true, _) => 0,
            (false, true) => exponent.checked_div_euclid(width).unwrap_or(0).saturating_mul(width),
            (false, false) => exponent.saturating_sub(width.saturating_sub(1)),
        };
        let mut mantissa = value.shifted(chosen.saturating_neg()).rounded(places);
        if mantissa.exponent() >= width {
            chosen = chosen.saturating_add(if engineering { width } else { 1 });
            mantissa = value.shifted(chosen.saturating_neg()).rounded(places);
        }
        Filling {
            whole: if value.is_zero() { "0".repeat(holders.len()) } else { mantissa.whole() },
            fraction: mantissa.fraction(),
            power: chosen.unsigned_abs().to_string(),
            below: chosen < 0,
            ..Filling::default()
        }
    }

    fn fractional(&self, value: &Digits) -> Option<Filling> {
        let part = value.ratio()?;
        let near = match self.bottom {
            Some(bottom) => fixed(&part, bottom)?,
            None => nearest(&part, largest(self.holders.bottom.len()))?,
        };
        let carried = near.top > 0 && near.top >= near.bottom;
        let top = if carried { 0 } else { near.top };
        let whole = if carried { value.rounded(0).whole() } else { value.whole() };
        let bottom = near.bottom.to_string();
        if self.holders.whole.is_empty() {
            let total = number(&whole)?.checked_mul(near.bottom)?.checked_add(top)?;
            return Some(Filling { top: total.to_string(), bottom, ..Filling::default() });
        }
        let hidden = top == 0;
        let whole = if whole.is_empty() && hidden { "0".to_owned() } else { whole };
        Some(Filling { whole, top: top.to_string(), bottom, hidden, ..Filling::default() })
    }

    fn laid(&self, filling: &Filling) -> String {
        let mut texts = Slots {
            whole: aligned_right(&self.holders.whole, &filling.whole, self.grouping).into_iter(),
            fraction: aligned_left(&self.holders.fraction, &filling.fraction).into_iter(),
            power: aligned_right(&self.holders.power, &filling.power, Grouping::Plain).into_iter(),
            top: aligned_right(&self.holders.top, &filling.top, Grouping::Plain).into_iter(),
            bottom: aligned_left(&self.holders.bottom, &filling.bottom).into_iter(),
        };
        let first = self.items.iter().position(|item| matches!(item, Printed::Slot { stretch: Stretch::Top, .. }));
        let last = self
            .items
            .iter()
            .rposition(|item| matches!(item, Printed::Slot { stretch: Stretch::Bottom, .. } | Printed::Denominator(_)));
        let hidden = |index: usize| {
            filling.hidden && first.is_some_and(|first| index >= first) && last.is_some_and(|last| index <= last)
        };
        let mut shown = String::new();
        for (index, item) in self.items.iter().enumerate() {
            let text = self.text(item, filling, &mut texts);
            if !hidden(index) {
                shown.push_str(&text);
            }
        }
        shown
    }

    fn text(&self, item: &Printed, filling: &Filling, texts: &mut Slots) -> String {
        match item {
            Printed::Literal(text) => text.clone(),
            Printed::Slot { stretch, .. } => texts.next(*stretch),
            Printed::Point if self.holders.whole.is_empty() => format!("{}.", filling.whole),
            Printed::Point => ".".to_owned(),
            Printed::Power { letter, plus } => {
                let sign = if filling.below {
                    "-"
                } else if *plus {
                    "+"
                } else {
                    ""
                };
                format!("{letter}{sign}")
            }
            Printed::Bar => "/".to_owned(),
            Printed::Denominator(bottom) => bottom.to_string(),
        }
    }

    fn take(&mut self, symbols: &[Symbol], index: usize, step: &Visit<'_>) {
        if *step.symbol == Symbol::Comma {
            self.separate(symbols, index, step.stretch);
        }
        if *step.symbol == Symbol::Percent {
            self.shift = self.shift.saturating_add(PERCENT_PLACES);
        }
        self.items.extend(printed(index, step));
    }

    fn separate(&mut self, symbols: &[Symbol], index: usize, stretch: Stretch) {
        let before = symbols.iter().take(index).any(is_digit);
        let marks = |symbol: &&Symbol| {
            matches!(symbol, Symbol::Digit(_) | Symbol::Point | Symbol::Exponent { .. } | Symbol::Slash)
        };
        let digit_follows = symbols.iter().skip(index.saturating_add(1)).find(marks).is_some_and(is_digit);
        if before && digit_follows && stretch == Stretch::Whole {
            self.grouping = Grouping::Thousands;
        } else if before && !digit_follows {
            self.shift = self.shift.saturating_sub(THOUSAND_PLACES);
        }
    }
}

fn printed(index: usize, step: &Visit<'_>) -> Option<Printed> {
    match step.symbol {
        Symbol::Literal(text) => Some(Printed::Literal(text.clone())),
        Symbol::Digit(holder) => Some(Printed::Slot { stretch: step.stretch, holder: *holder }),
        Symbol::Point => step.begins(Stretch::Whole, Stretch::Fraction).then_some(Printed::Point),
        Symbol::Percent => Some(Printed::Literal("%".to_owned())),
        Symbol::Slash if step.bar == Some(index) => Some(Printed::Bar),
        Symbol::Slash => Some(Printed::Literal("/".to_owned())),
        Symbol::Exponent { letter, plus } => {
            let begun = step.stretch == Stretch::Power && step.before != Stretch::Power;
            begun.then_some(Printed::Power { letter: *letter, plus: *plus })
        }
        Symbol::Comma
        | Symbol::At
        | Symbol::General
        | Symbol::Letters { .. }
        | Symbol::Meridiem(_)
        | Symbol::Elapsed { .. }
        | Symbol::Condition(_)
        | Symbol::Language(_)
        | Symbol::Break => None,
    }
}

pub(super) fn numeric(symbols: &[Symbol]) -> Numeric {
    let bar = bar(symbols);
    let stretches = bar.map_or_else(|| decimal_parts(symbols), |at| fraction_parts(symbols, at));
    let fixed = bar.and_then(|at| fixed_bottom(symbols, at));
    let mut numeric = Numeric { bottom: fixed.as_ref().map(|fixed| fixed.value), ..Numeric::default() };
    let mut before = Stretch::Whole;
    for (index, (symbol, stretch)) in symbols.iter().zip(stretches).enumerate() {
        match &fixed {
            Some(fixed) if index == fixed.start => numeric.items.push(Printed::Denominator(fixed.value)),
            Some(fixed) if index > fixed.start && index < fixed.end => {}
            Some(_) | None => numeric.take(symbols, index, &Visit { symbol, stretch, before, bar }),
        }
        before = stretch;
    }
    numeric.holders = Holders::of(&numeric.items);
    numeric
}

fn count(holders: &[Placeholder]) -> i32 {
    i32::try_from(holders.len()).unwrap_or(i32::MAX)
}

fn number(figures: &str) -> Option<u128> {
    figures.chars().try_fold(0_u128, |value, figure| {
        value.checked_mul(u128::from(RADIX))?.checked_add(u128::from(figure.to_digit(RADIX)?))
    })
}

const fn is_digit(symbol: &Symbol) -> bool {
    matches!(symbol, Symbol::Digit(_))
}

fn figure(symbol: &Symbol) -> Option<u32> {
    match symbol {
        Symbol::Literal(text) if text.len() == 1 => text.chars().next().and_then(|letter| letter.to_digit(RADIX)),
        Symbol::Digit(Placeholder::Zero) => Some(0),
        Symbol::Literal(_)
        | Symbol::Digit(_)
        | Symbol::Point
        | Symbol::Comma
        | Symbol::Percent
        | Symbol::Slash
        | Symbol::At
        | Symbol::General
        | Symbol::Exponent { .. }
        | Symbol::Letters { .. }
        | Symbol::Meridiem(_)
        | Symbol::Elapsed { .. }
        | Symbol::Condition(_)
        | Symbol::Language(_)
        | Symbol::Break => None,
    }
}

fn bar(symbols: &[Symbol]) -> Option<usize> {
    let at = symbols.iter().position(|symbol| matches!(symbol, Symbol::Slash))?;
    let before = symbols.iter().take(at).any(is_digit);
    let after = symbols.get(at.saturating_add(1)).is_some_and(|next| is_digit(next) || figure(next).is_some());
    (before && after).then_some(at)
}

fn decimal_parts(symbols: &[Symbol]) -> Vec<Stretch> {
    let mut stretch = Stretch::Whole;
    let mut stretches = Vec::with_capacity(symbols.len());
    for symbol in symbols {
        if matches!(symbol, Symbol::Point) && stretch == Stretch::Whole {
            stretch = Stretch::Fraction;
        } else if matches!(symbol, Symbol::Exponent { .. }) && stretch != Stretch::Power {
            stretch = Stretch::Power;
        }
        stretches.push(stretch);
    }
    stretches
}

fn fraction_parts(symbols: &[Symbol], at: usize) -> Vec<Stretch> {
    let last = symbols.iter().take(at).rposition(is_digit).unwrap_or(0);
    let first = symbols.iter().take(last).rposition(|symbol| !is_digit(symbol)).map_or(0, |gap| gap.saturating_add(1));
    let stretch = |index: usize| match index {
        after if after > at => Stretch::Bottom,
        top if top >= first => Stretch::Top,
        _ => Stretch::Whole,
    };
    (0..symbols.len()).map(stretch).collect()
}

fn fixed_bottom(symbols: &[Symbol], at: usize) -> Option<Divisor> {
    let start = at.saturating_add(1);
    let leading = symbols.get(start).and_then(figure).filter(|leading| *leading > 0)?;
    let mut value = u128::from(leading);
    let mut end = start.saturating_add(1);
    while let Some(next) = symbols.get(end).and_then(figure) {
        value = value.checked_mul(u128::from(RADIX))?.checked_add(u128::from(next))?;
        end = end.saturating_add(1);
    }
    Some(Divisor { value, start, end })
}
