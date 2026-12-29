const DAYS_PER_ERA: u64 = 146_097;
const DAYS_PER_FOUR_YEARS: u64 = 1_460;
const DAYS_PER_CENTURY: u64 = 36_524;
const LAST_DAY_OF_ERA: u64 = 146_096;
const YEARS_PER_ERA: u64 = 400;
const DAYS_PER_YEAR: u64 = 365;
const YEARS_PER_LEAP: u64 = 4;
const YEARS_PER_CENTURY: u64 = 100;
const MONTH_DAYS: u64 = 153;
const MONTH_STEPS: u64 = 5;
const MONTH_OFFSET: u64 = 2;
const MARCH: u64 = 3;
const LAST_MONTH: u64 = 12;
pub(crate) const FEBRUARY: u64 = 2;
pub(crate) const FROM_1601: u64 = 584_694;
pub(crate) const SECONDS_TO_1970: u64 = 11_644_473_600;
pub(crate) const DAY: u64 = 86_400;
pub(crate) const HOUR: u64 = 3_600;
pub(crate) const MINUTE: u64 = 60;
const TICKS_PER_SECOND: u64 = 10_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Civil {
    pub(crate) year: u64,
    pub(crate) month: u64,
    pub(crate) date: u64,
}

pub(crate) fn from_1601(ticks: u64) -> Option<u64> {
    ticks.checked_div(TICKS_PER_SECOND).filter(|_| ticks > 0)
}

pub(crate) fn civil(shifted: u64) -> Option<Civil> {
    let era = shifted.checked_div(DAYS_PER_ERA)?;
    let of_era = shifted.checked_rem(DAYS_PER_ERA)?;
    let year_of_era = year_of_era(of_era)?;
    let of_year = of_era.checked_sub(days_before(year_of_era)?)?;
    let phase = of_year.checked_mul(MONTH_STEPS)?.checked_add(MONTH_OFFSET)?.checked_div(MONTH_DAYS)?;
    let started = phase.checked_mul(MONTH_DAYS)?.checked_add(MONTH_OFFSET)?.checked_div(MONTH_STEPS)?;
    let date = of_year.checked_sub(started)?.checked_add(1)?;
    let counted = phase.checked_add(MARCH)?;
    let month = if counted > LAST_MONTH { counted.checked_sub(LAST_MONTH)? } else { counted };
    let year = year_of_era.checked_add(era.checked_mul(YEARS_PER_ERA)?)?.checked_add(u64::from(month <= FEBRUARY))?;
    Some(Civil { year, month, date })
}

fn year_of_era(of_era: u64) -> Option<u64> {
    let leaps = of_era
        .checked_div(DAYS_PER_FOUR_YEARS)?
        .checked_sub(of_era.checked_div(DAYS_PER_CENTURY)?)?
        .checked_add(of_era.checked_div(LAST_DAY_OF_ERA)?)?;
    of_era.checked_sub(leaps)?.checked_div(DAYS_PER_YEAR)
}

fn days_before(year_of_era: u64) -> Option<u64> {
    year_of_era
        .checked_mul(DAYS_PER_YEAR)?
        .checked_add(year_of_era.checked_div(YEARS_PER_LEAP)?)?
        .checked_sub(year_of_era.checked_div(YEARS_PER_CENTURY)?)
}
