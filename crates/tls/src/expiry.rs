use std::time::Duration;

use crate::identity::{Sourced, chain};
use crate::mistrust::{Mistrust, NO_CERTIFICATE, UNDATED};

const PARTS_TAG: u8 = 0x30;
const VERSION_TAG: u8 = 0xa0;
const SHORT_YEAR_TAG: u8 = 0x17;
const LONG_YEAR_TAG: u8 = 0x18;
const LONG_LENGTH: u8 = 0x80;
const MOST_LENGTH_BYTES: usize = 4;
const TURN_OF_CENTURY: u64 = 50;
const FIRST_YEAR: u64 = 1970;
const YEAR_DAYS: u64 = 365;
const DAYS_OF_MONTHS: [u64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
const LEAP_MONTH: u64 = 2;
const HOURS: u64 = 24;
const SIXTY: u64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificateMoment {
    pub since_1970: Duration,
    pub written: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validity {
    pub begins: CertificateMoment,
    pub ends: CertificateMoment,
}

struct DerField<'a> {
    tag: u8,
    content: &'a [u8],
}

struct DerFields<'a> {
    rest: &'a [u8],
}

impl<'a> DerFields<'a> {
    fn taken(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.rest.split_at_checked(count)?;
        self.rest = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.taken(1)?.first().copied()
    }

    fn length(&mut self) -> Option<usize> {
        let first = self.byte()?;
        if first < LONG_LENGTH {
            return Some(usize::from(first));
        }
        let count = usize::from(first.checked_sub(LONG_LENGTH)?);
        let digits = self.taken(count).filter(|_| (1..=MOST_LENGTH_BYTES).contains(&count))?;
        digits.iter().try_fold(0_usize, |sum, digit| sum.checked_mul(256)?.checked_add(usize::from(*digit)))
    }

    fn field(&mut self) -> Option<DerField<'a>> {
        let tag = self.byte()?;
        let length = self.length()?;
        Some(DerField { tag, content: self.taken(length)? })
    }

    fn sequence(&mut self) -> Option<Self> {
        self.field().filter(|field| field.tag == PARTS_TAG).map(|field| Self { rest: field.content })
    }
}

fn dates(certificate: &[u8]) -> Option<DerFields<'_>> {
    let mut signed = DerFields { rest: certificate }.sequence()?.sequence()?;
    if signed.field()?.tag == VERSION_TAG {
        signed.field()?;
    }
    signed.sequence()?;
    signed.sequence()?;
    signed.sequence()
}

fn figures(digits: &[u8]) -> Option<u64> {
    let digit = |byte: &u8| byte.is_ascii_digit().then(|| u64::from(byte & 0x0f));
    digits.iter().try_fold(0_u64, |sum, byte| sum.checked_mul(10)?.checked_add(digit(byte)?))
}

const fn leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn leaps_before(year: u64) -> Option<u64> {
    let before = year.checked_sub(1)?;
    (before / 4).checked_sub(before / 100)?.checked_add(before / 400)
}

fn days_before(year: u64) -> Option<u64> {
    let leaps = leaps_before(year)?.checked_sub(leaps_before(FIRST_YEAR)?)?;
    year.checked_sub(FIRST_YEAR)?.checked_mul(YEAR_DAYS)?.checked_add(leaps)
}

struct WrittenMoment {
    year: u64,
    month: u64,
    date: u64,
    hour: u64,
    minute: u64,
    second: u64,
}

impl WrittenMoment {
    fn read(field: &DerField<'_>) -> Option<Self> {
        let digits = field.content.strip_suffix(b"Z")?;
        let short = field.tag == SHORT_YEAR_TAG;
        let (year, rest) = digits.split_at_checked(if short { 2 } else { 4 })?;
        let within: Vec<u64> = rest.chunks(2).map(figures).collect::<Option<_>>()?;
        let [month, date, hour, minute, second] = within[..] else { return None };
        if !matches!(field.tag, SHORT_YEAR_TAG | LONG_YEAR_TAG) || !rest.len().is_multiple_of(2) {
            return None;
        }
        let century = match figures(year)? {
            _ if !short => 0,
            year if year < TURN_OF_CENTURY => 2000,
            _ => 1900,
        };
        Some(Self { year: figures(year)?.checked_add(century)?, month, date, hour, minute, second })
    }

    fn days(&self) -> Option<u64> {
        let leap = u64::from(leap(self.year));
        let months = || DAYS_OF_MONTHS.iter().zip(1_u64..);
        let own = months().find(|(_, month)| *month == self.month)?.0;
        let length = own.checked_add(if self.month == LEAP_MONTH { leap } else { 0 })?;
        let before: u64 = months().take_while(|(_, month)| *month < self.month).map(|(days, _)| days).sum();
        let passed = before.checked_add(if self.month > LEAP_MONTH { leap } else { 0 })?;
        let date = self.date.checked_sub(1).filter(|_| self.date <= length)?;
        days_before(self.year)?.checked_add(passed)?.checked_add(date)
    }

    fn seconds(&self) -> Option<u64> {
        let of_day = self.hour < HOURS && self.minute < SIXTY && self.second < SIXTY;
        let hours = self.days().filter(|_| of_day)?.checked_mul(HOURS)?.checked_add(self.hour)?;
        let minutes = hours.checked_mul(SIXTY)?.checked_add(self.minute)?;
        minutes.checked_mul(SIXTY)?.checked_add(self.second)
    }
}

fn moment(field: &DerField<'_>) -> Option<CertificateMoment> {
    let read = WrittenMoment::read(field)?;
    let since_1970 = Duration::from_secs(read.seconds()?);
    let WrittenMoment { year, month, date, hour, minute, second } = read;
    let written = format!("{year:04}-{month:02}-{date:02} {hour:02}:{minute:02}:{second:02} UTC");
    Some(CertificateMoment { since_1970, written })
}

#[must_use]
pub fn validity(certificate: &[u8]) -> Option<Validity> {
    let mut dates = dates(certificate)?;
    Some(Validity { begins: moment(&dates.field()?)?, ends: moment(&dates.field()?)? })
}

fn narrowed(held: Validity, other: Validity) -> Validity {
    Validity {
        begins: std::cmp::max_by_key(held.begins, other.begins, |begin| begin.since_1970),
        ends: std::cmp::min_by_key(held.ends, other.ends, |end| end.since_1970),
    }
}

pub fn expiry(certificate: &Sourced<'_>) -> Result<Validity, Mistrust> {
    let chain = chain(certificate, NO_CERTIFICATE)?;
    let held = chain.iter().map(|one| validity(one)).collect::<Option<Vec<Validity>>>();
    held.and_then(|held| held.into_iter().reduce(narrowed)).ok_or_else(|| certificate.unfit(UNDATED))
}
