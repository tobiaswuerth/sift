use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const WEEK: u64 = 7;
const SECONDS_PER_DAY: u64 = 86_400;
const PREFIX: &str = "Published ";

pub const MISSING_PUBLISH_DATE: &str = "names no publish date: start its notes with Published YYYY-MM-DD.";

fn leap(year: u64) -> bool {
    year.checked_rem(4) == Some(0) && (year.checked_rem(100) != Some(0) || year.checked_rem(400) == Some(0))
}

fn month_length(year: u64, month: u64) -> Option<u64> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if leap(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn day_number(date: &str) -> Option<u64> {
    let mut parts = date.split('-');
    let year: u64 = parts.next()?.parse().ok()?;
    let month: u64 = parts.next()?.parse().ok()?;
    let day: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || year < 1970 || day == 0 {
        return None;
    }
    let mut days = 0_u64;
    for each in 1970..year {
        days = days.checked_add(if leap(each) { 366 } else { 365 })?;
    }
    let length = month_length(year, month)?;
    if day > length {
        return None;
    }
    for each in 1..month {
        days = days.checked_add(month_length(year, each)?)?;
    }
    days.checked_add(day.checked_sub(1)?)
}

fn today_number() -> Option<u64> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    seconds.checked_div(SECONDS_PER_DAY)
}

fn published(notes: &str) -> Option<&str> {
    let rest = notes.strip_prefix(PREFIX)?;
    rest.get(..10)
}

#[must_use]
pub fn faults_at(root: &Path, today: u64) -> Vec<String> {
    let path = root.join("supply-chain").join("audits.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
    let Ok(parsed) = toml::from_str::<toml::Value>(&text) else {
        return vec![format!("{} cannot be parsed", path.display())];
    };
    let audits = parsed.get("audits").and_then(toml::Value::as_table);
    let mut found = Vec::new();
    for (name, held) in audits.into_iter().flatten() {
        let entries = held.as_array().into_iter().flatten();
        for entry in entries {
            let notes = entry.get("notes").and_then(toml::Value::as_str).unwrap_or_default();
            let Some(date) = published(notes) else {
                found.push(format!("audits.{name} {MISSING_PUBLISH_DATE}"));
                continue;
            };
            let Some(day) = day_number(date) else {
                found.push(format!("audits.{name} names an unreadable publish date `{date}`: use YYYY-MM-DD"));
                continue;
            };
            let old = today.checked_sub(day);
            if old.is_none_or(|age| age < WEEK) {
                found.push(format!(
                    "audits.{name} names publish date {date}, younger than {WEEK} days at this commit: wait or pick an older release"
                ));
            }
        }
    }
    found
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    today_number().map_or_else(Vec::new, |today| faults_at(root, today))
}
