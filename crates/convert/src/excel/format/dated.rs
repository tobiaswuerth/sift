use sift_core::num::far;

use super::digits::Digits;
use super::symbol::{Halves, Placeholder, Symbol};
use crate::excel::calendar::{Day, Epoch, day};
use crate::excel::reference::RADIX;

const SECONDS_PER_DAY: u128 = 86_400;
const SECONDS_PER_HOUR: u128 = 3_600;
const SECONDS_PER_MINUTE: u128 = 60;
const HOURS_PER_HALF_DAY: u128 = 12;
const MOST_SUBSECOND_FIGURES: usize = 3;
const SHORT_NAME: usize = 3;
const CENTURY: u64 = 100;
const PADDED: usize = 2;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Component {
    Literal(String),
    Year(usize),
    Month(usize),
    Date(usize),
    Time(TimePart),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TimePart {
    Hour(usize),
    Minute(usize),
    Second(usize),
    Subsecond(usize),
    Meridiem(Halves),
    Elapsed { letter: char, count: usize },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Dated {
    components: Vec<Component>,
    places: usize,
    twelve: bool,
}

struct Daytime {
    day: Day,
    seconds: u128,
    sub: u128,
    units: u128,
    per_second: u128,
}

impl Dated {
    pub(super) fn shown(&self, value: &Digits, epoch: Epoch) -> Option<String> {
        let stamp = daytime(value, epoch, self.places)?;
        Some(self.components.iter().map(|component| self.part(component, &stamp)).collect())
    }

    fn part(&self, component: &Component, stamp: &Daytime) -> String {
        match component {
            Component::Literal(text) => text.clone(),
            Component::Year(count) if *count <= PADDED => {
                format!("{:02}", stamp.day.year.checked_rem(CENTURY).unwrap_or(0))
            }
            Component::Year(_) => format!("{:04}", stamp.day.year),
            Component::Month(count) => month(stamp.day.month, *count),
            Component::Date(count) => date(&stamp.day, *count),
            Component::Time(clock) => self.time(clock, stamp),
        }
    }

    fn time(&self, clock: &TimePart, stamp: &Daytime) -> String {
        match clock {
            TimePart::Hour(count) => padded(self.hour(stamp), *count),
            TimePart::Minute(count) => {
                padded(minutes(stamp.seconds).checked_rem(SECONDS_PER_MINUTE).unwrap_or(0), *count)
            }
            TimePart::Second(count) => padded(stamp.seconds.checked_rem(SECONDS_PER_MINUTE).unwrap_or(0), *count),
            TimePart::Subsecond(count) => subsecond(stamp, self.places, *count),
            TimePart::Meridiem(halves) => meridiem(stamp.seconds, *halves).to_owned(),
            TimePart::Elapsed { letter, count } => padded(elapsed(stamp, *letter), *count),
        }
    }

    fn hour(&self, stamp: &Daytime) -> u128 {
        let hour = stamp.seconds.checked_div(SECONDS_PER_HOUR).unwrap_or(0);
        if !self.twelve {
            return hour;
        }
        match hour.checked_rem(HOURS_PER_HALF_DAY).unwrap_or(0) {
            0 => HOURS_PER_HALF_DAY,
            other => other,
        }
    }
}

pub(super) fn dated(symbols: &[Symbol]) -> Dated {
    let mut components: Vec<Component> = Vec::new();
    for (index, symbol) in symbols.iter().enumerate() {
        let after_second = matches!(components.last(), Some(Component::Time(TimePart::Second(_))));
        if let Some(Component::Time(TimePart::Subsecond(places))) = components.last_mut()
            && matches!(symbol, Symbol::Digit(Placeholder::Zero))
        {
            *places = places.saturating_add(1).min(MOST_SUBSECOND_FIGURES);
            continue;
        }
        let component = match symbol {
            Symbol::Point if after_second => Some(Component::Time(TimePart::Subsecond(0))),
            Symbol::Letters { letter, count } => Some(lettered(symbols, index, *letter, *count)),
            Symbol::Meridiem(halves) => Some(Component::Time(TimePart::Meridiem(*halves))),
            Symbol::Elapsed { letter, count } => {
                Some(Component::Time(TimePart::Elapsed { letter: *letter, count: *count }))
            }
            Symbol::Literal(_)
            | Symbol::Digit(_)
            | Symbol::Point
            | Symbol::Comma
            | Symbol::Percent
            | Symbol::Slash
            | Symbol::At
            | Symbol::General
            | Symbol::Exponent { .. }
            | Symbol::Condition(_)
            | Symbol::Break => spelled(symbol).map(Component::Literal),
        };
        components.extend(component);
    }
    let subsecond = |component: &Component| {
        if let Component::Time(TimePart::Subsecond(places)) = component { Some(*places) } else { None }
    };
    let places = components.iter().filter_map(subsecond).max().unwrap_or(0);
    let twelve = components.iter().any(|component| matches!(component, Component::Time(TimePart::Meridiem(_))));
    Dated { components, places, twelve }
}

fn lettered(symbols: &[Symbol], index: usize, letter: char, count: usize) -> Component {
    match letter {
        'y' => Component::Year(count),
        'd' => Component::Date(count),
        'h' => Component::Time(TimePart::Hour(count)),
        's' => Component::Time(TimePart::Second(count)),
        _ if minute(symbols, index) => Component::Time(TimePart::Minute(count)),
        _ => Component::Month(count),
    }
}

fn minute(symbols: &[Symbol], index: usize) -> bool {
    let timed = |symbol: &&Symbol| unit(symbol).is_some();
    let previous = symbols.iter().take(index).rev().find(timed).and_then(unit);
    let next = symbols.iter().skip(index.saturating_add(1)).find(timed).and_then(unit);
    previous == Some('h') || next == Some('s')
}

const fn unit(symbol: &Symbol) -> Option<char> {
    match symbol {
        Symbol::Letters { letter, .. } | Symbol::Elapsed { letter, .. } => Some(*letter),
        Symbol::Literal(_)
        | Symbol::Digit(_)
        | Symbol::Point
        | Symbol::Comma
        | Symbol::Percent
        | Symbol::Slash
        | Symbol::At
        | Symbol::General
        | Symbol::Exponent { .. }
        | Symbol::Meridiem(_)
        | Symbol::Condition(_)
        | Symbol::Break => None,
    }
}

fn spelled(symbol: &Symbol) -> Option<String> {
    match symbol {
        Symbol::Literal(text) => Some(text.clone()),
        Symbol::Point => Some(".".to_owned()),
        Symbol::Comma => Some(",".to_owned()),
        Symbol::Slash => Some("/".to_owned()),
        Symbol::Digit(_)
        | Symbol::Percent
        | Symbol::Exponent { .. }
        | Symbol::At
        | Symbol::General
        | Symbol::Letters { .. }
        | Symbol::Meridiem(_)
        | Symbol::Elapsed { .. }
        | Symbol::Condition(_)
        | Symbol::Break => None,
    }
}

fn daytime(value: &Digits, epoch: Epoch, places: usize) -> Option<Daytime> {
    let per_second = u128::from(RADIX).checked_pow(u32::try_from(places).unwrap_or(u32::MAX))?;
    let per_day = SECONDS_PER_DAY.checked_mul(per_second)?;
    let units = value.scaled(per_day)?;
    let serial = u64::try_from(units.checked_div(per_day)?).unwrap_or(u64::MAX);
    let within = units.checked_rem(per_day)?;
    Some(Daytime {
        day: day(serial, epoch)?,
        seconds: within.checked_div(per_second)?,
        sub: within.checked_rem(per_second)?,
        units,
        per_second,
    })
}

fn month(number: u64, count: usize) -> String {
    let name = MONTHS.get(far(number.saturating_sub(1))).copied().unwrap_or_default();
    match count {
        1 => number.to_string(),
        2 => format!("{number:02}"),
        3 => name.get(..SHORT_NAME).unwrap_or(name).to_owned(),
        4 => name.to_owned(),
        _ => name.chars().take(1).collect(),
    }
}

fn date(day: &Day, count: usize) -> String {
    let name = WEEKDAYS.get(far(day.weekday)).copied().unwrap_or_default();
    match count {
        1 => day.date.to_string(),
        2 => format!("{:02}", day.date),
        3 => name.get(..SHORT_NAME).unwrap_or(name).to_owned(),
        _ => name.to_owned(),
    }
}

fn minutes(seconds: u128) -> u128 {
    seconds.checked_div(SECONDS_PER_MINUTE).unwrap_or(0)
}

fn elapsed(stamp: &Daytime, letter: char) -> u128 {
    let seconds = stamp.units.checked_div(stamp.per_second).unwrap_or(0);
    match letter {
        'h' => seconds.checked_div(SECONDS_PER_HOUR).unwrap_or(0),
        'm' => minutes(seconds),
        _ => seconds,
    }
}

fn subsecond(stamp: &Daytime, places: usize, count: usize) -> String {
    let figures = format!("{:0places$}", stamp.sub);
    format!(".{}", figures.get(..count).unwrap_or_default())
}

fn meridiem(seconds: u128, halves: Halves) -> &'static str {
    let morning = seconds.checked_div(SECONDS_PER_HOUR).unwrap_or(0) < HOURS_PER_HALF_DAY;
    if morning { halves.morning } else { halves.evening }
}

fn padded(value: u128, count: usize) -> String {
    let width = count.clamp(1, PADDED);
    format!("{value:0width$}")
}
