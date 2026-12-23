use std::cmp::Ordering;

use crate::calendar::{DAY, FROM_1601, HOUR, MINUTE, civil};

const HEADER_START: usize = 4;
const HEADER_SIZE_AT: usize = 2;
const RULE_BYTES: usize = 66;
const RULE_YEAR_AT: usize = 6;
const BIAS_AT: usize = 22;
const STANDARD_BIAS_AT: usize = 26;
const DAYLIGHT_BIAS_AT: usize = 30;
const TO_STANDARD_AT: usize = 34;
const TO_DAYLIGHT_AT: usize = 50;
const HALVES: usize = 2;
const LAST_WEEK: u64 = 5;
const DAYS_PER_WEEK: u64 = 7;
const WEEKDAY_OF_1601: u64 = 1;
const BIAS_UNIT: i64 = 60;

struct ZoneTurn {
    month: u64,
    weekday: u64,
    week: u64,
    seconds: u64,
}

impl ZoneTurn {
    fn read(rule: &[u8], at: usize) -> Option<Self> {
        let part = |place: usize| half(rule, place.checked_mul(HALVES)?.checked_add(at)?).map(u64::from);
        let hours = part(4)?.checked_mul(HOUR)?;
        let minutes = part(5)?.checked_mul(MINUTE)?;
        let seconds = hours.checked_add(minutes)?.checked_add(part(6)?)?;
        (part(0)? == 0).then_some(Self { month: part(1)?, weekday: part(2)?, week: part(3)?, seconds })
    }

    fn passed(&self, local: u64) -> Option<bool> {
        let day = local.checked_div(DAY)?;
        let today = civil(day.checked_add(FROM_1601)?)?;
        let first = day.checked_sub(today.date.checked_sub(1)?)?;
        let weekday = first.checked_add(WEEKDAY_OF_1601)?.checked_rem(DAYS_PER_WEEK)?;
        let until = self.weekday.checked_add(DAYS_PER_WEEK)?.checked_sub(weekday)?.checked_rem(DAYS_PER_WEEK)?;
        let weeks = self.week.min(LAST_WEEK).checked_sub(1)?.checked_mul(DAYS_PER_WEEK)?;
        let counted = first.checked_add(until)?.checked_add(weeks)?;
        let inside = civil(counted.checked_add(FROM_1601)?)?.month == today.month;
        let turning = if inside { counted } else { counted.checked_sub(DAYS_PER_WEEK)? };
        Some(match today.month.cmp(&self.month) {
            Ordering::Less => false,
            Ordering::Greater => true,
            Ordering::Equal => local >= turning.checked_mul(DAY)?.checked_add(self.seconds)?,
        })
    }
}

struct ZoneRule {
    year: u64,
    standard: i64,
    daylight: i64,
    to_standard: ZoneTurn,
    to_daylight: ZoneTurn,
}

impl ZoneRule {
    fn read(rule: &[u8]) -> Option<Self> {
        let bias = signed(rule, BIAS_AT)?;
        let ahead = |at: usize| bias.checked_add(signed(rule, at)?)?.checked_mul(BIAS_UNIT)?.checked_neg();
        Some(Self {
            year: half(rule, RULE_YEAR_AT).map(u64::from)?,
            standard: ahead(STANDARD_BIAS_AT)?,
            daylight: ahead(DAYLIGHT_BIAS_AT)?,
            to_standard: ZoneTurn::read(rule, TO_STANDARD_AT)?,
            to_daylight: ZoneTurn::read(rule, TO_DAYLIGHT_AT)?,
        })
    }

    fn local(&self, seconds: u64) -> Option<u64> {
        let standard = seconds.checked_add_signed(self.standard)?;
        if self.to_daylight.month == 0 {
            return Some(standard);
        }
        let daylight = seconds.checked_add_signed(self.daylight)?;
        let begun = self.to_daylight.passed(standard)?;
        let ended = self.to_standard.passed(daylight)?;
        let within_a_year = self.to_daylight.month < self.to_standard.month;
        let summer = if within_a_year { begun && !ended } else { begun || !ended };
        Some(if summer { daylight } else { standard })
    }
}

pub(super) struct ItemZone {
    rules: Vec<ZoneRule>,
}

impl ItemZone {
    pub(super) fn read(definition: &[u8]) -> Option<Self> {
        let first = usize::from(half(definition, HEADER_SIZE_AT)?).checked_add(HEADER_START)?;
        let rules = definition.get(first..)?.as_chunks::<RULE_BYTES>().0;
        let rules: Vec<ZoneRule> = rules.iter().map(|rule| ZoneRule::read(rule)).collect::<Option<_>>()?;
        (!rules.is_empty()).then_some(Self { rules })
    }

    pub(super) fn local(&self, seconds: u64) -> Option<u64> {
        let year = civil(seconds.checked_div(DAY)?.checked_add(FROM_1601)?)?.year;
        let begun = self.rules.iter().filter(|rule| rule.year <= year).max_by_key(|rule| rule.year);
        begun.or_else(|| self.rules.first())?.local(seconds)
    }
}

fn half(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..)?.first_chunk::<2>().map(|half| u16::from_le_bytes(*half))
}

fn signed(bytes: &[u8], at: usize) -> Option<i64> {
    bytes.get(at..)?.first_chunk::<4>().map(|whole| i64::from(i32::from_le_bytes(*whole)))
}
