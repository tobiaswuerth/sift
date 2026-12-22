use crate::calendar::{self, FEBRUARY};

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
    let found = calendar::civil(shifted)?;
    Some(Day { year: found.year, month: found.month, date: found.date, weekday })
}
