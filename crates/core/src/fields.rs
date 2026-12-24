use crate::words::folded;

pub const MARK: char = '\u{1}';
const SPLIT: char = '=';
const MOST_FIELDS: usize = 64;
pub(crate) const MOST_FIELD_NAME: usize = 200;
const MOST_VALUE: usize = 200;
pub const DAY_MARK: char = '-';
pub const CLOCK_MARK: char = ':';
const TIME_MARK: char = 't';
const UTC_MARK: char = 'z';
const OFFSET_MARKS: [char; 2] = ['+', '-'];
const FRACTION_MARK: char = '.';
const DAY_MARKS: usize = 2;
const FIELD_LEAST_DATE: usize = 7;
pub const PAGES: &str = "pages";
pub const PAGES_WITHOUT_TEXT: &str = "pages_without_text";
pub const PAGES_UNREAD: &str = "pages_unread";
pub const UNREAD_CAUSE: &str = "unread_cause";

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldValue {
    pub name: String,
    pub value: String,
}

#[must_use]
pub fn normalised(value: &str) -> String {
    folded(value).trim().to_owned()
}

#[must_use]
pub fn term(key: &str, value: &str) -> String {
    format!("{MARK}{}{SPLIT}{}", folded(key.trim()), normalised(value))
}

#[must_use]
pub fn counted(fields: &[FieldValue], name: &str) -> u64 {
    fields.iter().find(|field| field.name == name).map_or(0, |field| field.value.trim().parse().unwrap_or(0))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldFields {
    values: Vec<FieldValue>,
    dropped: u64,
    first_dropped: Option<String>,
}

impl HeldFields {
    pub fn hold(&mut self, name: &str, value: &str) {
        let name = name.trim();
        let named = !name.is_empty() && name.len() <= MOST_FIELD_NAME && !name.contains(SPLIT);
        let valued = !value.trim().is_empty() && value.len() <= MOST_VALUE;
        if named && valued && self.values.len() < MOST_FIELDS {
            self.values.push(FieldValue { name: name.to_owned(), value: value.to_owned() });
        } else {
            self.leave_out(name);
        }
    }

    pub fn leave_out(&mut self, name: &str) {
        self.dropped = self.dropped.saturating_add(1);
        let shown = name.get(..name.floor_char_boundary(MOST_FIELD_NAME)).unwrap_or(name);
        self.first_dropped.get_or_insert_with(|| shown.to_owned());
    }

    #[must_use]
    pub fn values(&self) -> &[FieldValue] {
        &self.values
    }

    #[must_use]
    pub fn into_values(self) -> Vec<FieldValue> {
        self.values
    }

    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    #[must_use]
    pub fn first_dropped(&self) -> Option<&str> {
        self.first_dropped.as_deref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateParts<'a> {
    pub day: &'a str,
    pub time: &'a str,
}

#[must_use]
pub fn dated(value: &str) -> Option<DateParts<'_>> {
    let whole_day = |day: &str| day.matches(DAY_MARK).count() == DAY_MARKS;
    let spaced = || value.split_once(' ').filter(|(day, time)| whole_day(day) && time.contains(CLOCK_MARK));
    let found = match value.split_once(TIME_MARK).or_else(spaced) {
        Some((_, "")) => return None,
        Some((day, time)) => DateParts { day, time: clock(time)? },
        None => DateParts { day: value, time: "" },
    };
    let made_of = |part: &str, mark: char| part.chars().all(|letter| letter.is_ascii_digit() || letter == mark);
    let begun = found.day.starts_with(|letter: char| letter.is_ascii_digit());
    (begun && made_of(found.day, DAY_MARK) && made_of(found.time, CLOCK_MARK)).then_some(found)
}

fn clock(time: &str) -> Option<&str> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let local = match (time.strip_suffix(UTC_MARK), time.rsplit_once(OFFSET_MARKS)) {
        (Some(local), _) => local,
        (None, Some((local, offset))) if digits(&offset.replacen(CLOCK_MARK, "", 1)) => local,
        (None, Some(_)) => return None,
        (None, None) => time,
    }
    .trim();
    match local.split_once(FRACTION_MARK) {
        Some((whole, fraction)) => digits(fraction).then_some(whole),
        None => Some(local),
    }
    .filter(|whole| !whole.is_empty())
}

#[must_use]
pub fn date_like(value: &str) -> bool {
    value.len() >= FIELD_LEAST_DATE && dated(value).is_some()
}
