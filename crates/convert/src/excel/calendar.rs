const LAST_FROM_1900: u64 = 2_958_465;
const LAST_FROM_1904: u64 = 2_957_003;
const LEAP_DAY_1900: u64 = 60;
const LEAP_DATE_1900: u64 = 29;
const FROM_1900_BEFORE_LEAP_DAY: u64 = 693_900;
const FROM_1900_AFTER_LEAP_DAY: u64 = 693_899;
const FROM_1904: u64 = 695_361;
const SHIFT_1904: u64 = 1_462;
const WEEK: u64 = 7;
const SATURDAY_1900: u64 = 6;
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
const FEBRUARY: u64 = 2;
const EXCEL_YEAR: u64 = 1900;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Epoch {
    From1900,
    From1904,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Day {
    pub(super) year: u64,
    pub(super) month: u64,
    pub(super) date: u64,
    pub(super) weekday: u64,
}

pub(super) const fn last_serial(epoch: Epoch) -> u64 {
    match epoch {
        Epoch::From1900 => LAST_FROM_1900,
        Epoch::From1904 => LAST_FROM_1904,
    }
}

pub(super) fn day(serial: u64, epoch: Epoch) -> Option<Day> {
    if serial > last_serial(epoch) {
        return None;
    }
    let counted = match epoch {
        Epoch::From1900 => serial,
        Epoch::From1904 => serial.checked_add(SHIFT_1904)?,
    };
    let weekday = counted.checked_add(SATURDAY_1900)?.checked_rem(WEEK)?;
    let excel = |month: u64, date: u64| Day { year: EXCEL_YEAR, month, date, weekday };
    match (epoch, serial) {
        (Epoch::From1900, 0) => Some(excel(1, 0)),
        (Epoch::From1900, LEAP_DAY_1900) => Some(excel(FEBRUARY, LEAP_DATE_1900)),
        (Epoch::From1900, before) if before < LEAP_DAY_1900 => {
            civil(before.checked_add(FROM_1900_BEFORE_LEAP_DAY)?, weekday)
        }
        (Epoch::From1900, after) => civil(after.checked_add(FROM_1900_AFTER_LEAP_DAY)?, weekday),
        (Epoch::From1904, from) => civil(from.checked_add(FROM_1904)?, weekday),
    }
}

fn civil(shifted: u64, weekday: u64) -> Option<Day> {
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
    Some(Day { year, month, date, weekday })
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
