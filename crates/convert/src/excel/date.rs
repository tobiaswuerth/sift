mod syntax;

use self::syntax::tokens;

const SECONDS_PER_DAY: f64 = 86_400.0;
const MILLIS_SCALES: [f64; 4] = [1.0, 10.0, 100.0, 1_000.0];
const INTEGER_SCALES: [i64; 4] = [1, 10, 100, 1_000];
const MOST_FRACTION_DIGITS: usize = 3;
const UNIX_FROM_1900: i64 = 25_569;
const UNIX_FROM_1904: i64 = 24_107;
const DAYS_1900_FROM_UNIX: i64 = 719_468;
const MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTHS_LONG: [&str; 12] = [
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
const WEEKDAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const WEEKDAYS_LONG: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Epoch {
    From1900,
    From1904,
}

#[derive(Clone, Copy)]
pub(super) struct MeridiemStyle {
    pub(super) lower: bool,
    pub(super) short: bool,
}

pub(super) enum DateToken {
    Text(String),
    Year(usize),
    Month(usize),
    Day(usize),
    Hour(usize),
    Second(usize),
    Fraction(usize),
    Meridiem(MeridiemStyle),
    Elapsed { unit: ElapsedUnit, count: usize },
}

pub(super) enum ElapsedUnit {
    Hour,
    Minute,
    Second,
}

struct Calendar {
    year: i64,
    month: u32,
    day: u32,
    weekday: u32,
}

struct DateMoment {
    calendar: Calendar,
    hour: u32,
    minute: u32,
    second: u32,
    fraction: u32,
    fraction_digits: usize,
    elapsed_hours: i64,
    elapsed_minutes: i64,
    elapsed_seconds: i64,
}

struct Units {
    seconds: u32,
    fraction: u32,
    extra_day: bool,
}

pub(crate) fn is_date(code: &str) -> bool {
    tokens(code).iter().any(|token| !matches!(token, DateToken::Text(_)))
}

pub(crate) fn render(code: &str, value: f64, epoch: Epoch) -> String {
    let tokens = tokens(code);
    let digits = fraction_digits(&tokens);
    let moment = moment(value, epoch, digits);
    let mut shown = String::new();
    for (index, token) in tokens.iter().enumerate() {
        match token {
            DateToken::Text(text) => shown.push_str(text),
            DateToken::Year(count) => {
                shown.push_str(&year(year_value(moment.calendar.year, *count), *count));
            }
            DateToken::Month(count) => month(&mut shown, &moment, &tokens, index, *count),
            DateToken::Day(count) => shown.push_str(&day(&moment.calendar, *count)),
            DateToken::Hour(count) => shown.push_str(&hour(&moment, &tokens, *count)),
            DateToken::Second(count) => shown.push_str(&padded(moment.second, *count)),
            DateToken::Fraction(_) => {
                shown.push('.');
                shown.push_str(&padded(moment.fraction, moment.fraction_digits));
            }
            DateToken::Meridiem(style) => shown.push_str(&meridiem(moment.hour, *style)),
            DateToken::Elapsed { unit, count } => shown.push_str(&elapsed(&moment, unit, *count)),
        }
    }
    shown
}

fn fraction_digits(tokens: &[DateToken]) -> usize {
    let mut digits = 0_usize;
    for token in tokens {
        if let DateToken::Fraction(count) = token {
            digits = digits.max(*count).min(MOST_FRACTION_DIGITS);
        }
    }
    digits
}

fn year_value(year: i64, count: usize) -> u32 {
    let selected = if count <= 2 { year.rem_euclid(100) } else { year.rem_euclid(10_000) };
    u32::try_from(selected).unwrap_or(0)
}

fn year(value: u32, count: usize) -> String {
    padded(value, if count <= 2 { 2 } else { 4 })
}

fn month(shown: &mut String, moment: &DateMoment, tokens: &[DateToken], at: usize, count: usize) {
    if minute_context(tokens, at) {
        shown.push_str(&padded(moment.minute, count));
        return;
    }
    let calendar = &moment.calendar;
    let month_index = usize::try_from(calendar.month.saturating_sub(1)).unwrap_or(0);
    let name = match count {
        1 => {
            shown.push_str(&calendar.month.to_string());
            return;
        }
        2 => {
            shown.push_str(&padded(calendar.month, 2));
            return;
        }
        3 => MONTHS_SHORT.get(month_index).copied().unwrap_or(""),
        4 => MONTHS_LONG.get(month_index).copied().unwrap_or(""),
        _ => {
            let first = MONTHS_LONG.get(month_index).and_then(|name| name.chars().next()).unwrap_or(' ');
            shown.push(first);
            return;
        }
    };
    shown.push_str(name);
}

fn day(calendar: &Calendar, count: usize) -> String {
    let weekday = usize::try_from(calendar.weekday).unwrap_or(0);
    match count {
        1 => calendar.day.to_string(),
        2 => padded(calendar.day, 2),
        3 => WEEKDAYS_SHORT.get(weekday).copied().unwrap_or("").to_owned(),
        _ => WEEKDAYS_LONG.get(weekday).copied().unwrap_or("").to_owned(),
    }
}

fn hour(moment: &DateMoment, tokens: &[DateToken], count: usize) -> String {
    let twelve = tokens.iter().any(|token| matches!(token, DateToken::Meridiem(_)));
    let selected = if twelve {
        let rest = moment.hour.checked_rem(12).unwrap_or(0);
        if rest == 0 { 12 } else { rest }
    } else {
        moment.hour
    };
    padded(selected, count)
}

fn meridiem(hour: u32, style: MeridiemStyle) -> String {
    let morning = hour < 12;
    let long = !style.short;
    let upper = if morning {
        if long { "AM" } else { "A" }
    } else if long {
        "PM"
    } else {
        "P"
    };
    if style.lower { upper.to_ascii_lowercase() } else { upper.to_owned() }
}

fn elapsed(moment: &DateMoment, unit: &ElapsedUnit, count: usize) -> String {
    let width = if count >= 2 { 2 } else { 1 };
    let selected = match unit {
        ElapsedUnit::Hour => moment.elapsed_hours,
        ElapsedUnit::Minute => moment.elapsed_minutes,
        ElapsedUnit::Second => moment.elapsed_seconds,
    };
    let value = u32::try_from(selected.rem_euclid(1_000_000_000)).unwrap_or(0);
    padded(value, width)
}

fn padded(value: u32, count: usize) -> String {
    let width = if count >= 2 { 2 } else { 1 };
    format!("{value:0width$}")
}

fn minute_context(tokens: &[DateToken], at: usize) -> bool {
    let previous = tokens.iter().take(at).rev().find(|token| !matches!(token, DateToken::Text(_)));
    if matches!(previous, Some(DateToken::Hour(_) | DateToken::Elapsed { unit: ElapsedUnit::Hour, .. })) {
        return true;
    }
    let next = tokens.iter().skip(at.saturating_add(1)).find(|token| !matches!(token, DateToken::Text(_)));
    matches!(next, Some(DateToken::Second(_) | DateToken::Elapsed { unit: ElapsedUnit::Second, .. }))
}

fn moment(value: f64, epoch: Epoch, digits: usize) -> DateMoment {
    let days = value.floor().to_string().parse::<i64>().unwrap_or(0);
    let scale = INTEGER_SCALES.get(digits).copied().unwrap_or(1_000);
    let float_scale = MILLIS_SCALES.get(digits).copied().unwrap_or(1_000.0);
    let scaled = (value.fract() * SECONDS_PER_DAY * float_scale).round().to_string().parse::<i64>().unwrap_or(0);
    let day_units = 86_400_i64.saturating_mul(scale);
    let (partial, extra_day) =
        if scaled >= day_units { (scaled.checked_rem(day_units).unwrap_or(0), true) } else { (scaled, false) };
    let total_seconds = partial.checked_div(scale).unwrap_or(0);
    let fraction_units = partial.checked_rem(scale).unwrap_or(0);
    let divided = Units {
        seconds: u32::try_from(total_seconds.rem_euclid(86_400)).unwrap_or(0),
        fraction: u32::try_from(fraction_units.rem_euclid(scale)).unwrap_or(0),
        extra_day,
    };
    let serial = if divided.extra_day { days.saturating_add(1) } else { days };
    let calendar = calendar(serial, epoch);
    let whole_seconds = divided.seconds;
    let elapsed = (value * SECONDS_PER_DAY).round().to_string().parse::<i64>().unwrap_or(0);
    DateMoment {
        calendar,
        hour: whole_seconds.checked_div(3_600).unwrap_or(0),
        minute: whole_seconds.checked_rem(3_600).unwrap_or(0).checked_div(60).unwrap_or(0),
        second: whole_seconds.checked_rem(60).unwrap_or(0),
        fraction: divided.fraction,
        fraction_digits: digits,
        elapsed_hours: elapsed.checked_div(3_600).unwrap_or(0),
        elapsed_minutes: elapsed.checked_div(60).unwrap_or(0),
        elapsed_seconds: elapsed,
    }
}

fn calendar(serial: i64, epoch: Epoch) -> Calendar {
    if epoch == Epoch::From1900 && serial == 60 {
        return Calendar { year: 1900, month: 2, day: 29, weekday: 3 };
    }
    let unix = if epoch == Epoch::From1904 {
        serial.saturating_sub(UNIX_FROM_1904)
    } else {
        let adjusted = if serial < 60 { serial.saturating_add(1) } else { serial };
        adjusted.saturating_sub(UNIX_FROM_1900)
    };
    let weekday = u32::try_from(unix.rem_euclid(7).saturating_add(4).checked_rem(7).unwrap_or(0)).unwrap_or(0);
    let calendar = civil(unix);
    Calendar { weekday, ..calendar }
}

fn civil(unix: i64) -> Calendar {
    let shifted = unix.saturating_add(DAYS_1900_FROM_UNIX);
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.saturating_sub(era.saturating_mul(146_097));
    let year_of_era = day_of_era
        .saturating_sub(day_of_era.checked_div(1_460).unwrap_or(0))
        .saturating_add(day_of_era.checked_div(36_524).unwrap_or(0))
        .saturating_sub(day_of_era.checked_div(146_096).unwrap_or(0))
        .checked_div(365)
        .unwrap_or(0);
    let year = year_of_era.saturating_add(era.saturating_mul(400));
    let day_of_year = day_of_era.saturating_sub(
        year_of_era
            .saturating_mul(365)
            .saturating_add(year_of_era.checked_div(4).unwrap_or(0))
            .saturating_sub(year_of_era.checked_div(100).unwrap_or(0)),
    );
    let month_phase = day_of_year.saturating_mul(5).saturating_add(2).checked_div(153).unwrap_or(0);
    let day = day_of_year
        .saturating_sub(month_phase.saturating_mul(153).saturating_add(2).checked_div(5).unwrap_or(0))
        .saturating_add(1);
    let month = if month_phase < 10 { month_phase.saturating_add(3) } else { month_phase.saturating_sub(9) };
    let year = if month <= 2 { year.saturating_add(1) } else { year };
    Calendar { year, month: u32::try_from(month).unwrap_or(1), day: u32::try_from(day).unwrap_or(1), weekday: 0 }
}
