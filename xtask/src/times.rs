use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::configs::RUNNER;

const TIMES: &str = "target/nextest/default/times.xml";
const CASE: &str = "<testcase ";
const LIMITLESS: &str = ".config/nextest.toml gives no test a limit in whole seconds: name it as `period = \"10s\"`";
const UNTIMED: &str =
    "the run did not tell the time of each test: `[profile.default.junit]` of .config/nextest.toml names the file";
pub const UNCLEARED: &str = "the times of an earlier run cannot be removed";
const SHARE: u32 = 2;
const SLOW: &str = "and on a busy machine it runs out of them: shorten it, or split it by its cases";

#[derive(Debug, PartialEq, Eq)]
struct Timed {
    name: String,
    took: Duration,
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = tag.split_once(&format!(" {name}=\""))?;
    rest.split_once('"').map(|(value, _)| value)
}

fn timed(tag: &str) -> Option<Timed> {
    let took = attribute(tag, "time")?.parse().ok().and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())?;
    Some(Timed { name: format!("{} {}", attribute(tag, "classname")?, attribute(tag, "name")?), took })
}

#[must_use]
pub fn limit(config: &str) -> Option<Duration> {
    let parsed: toml::Value = toml::from_str(config).ok()?;
    let period = parsed.get("profile")?.get("default")?.get("slow-timeout")?.get("period")?.as_str()?;
    period.strip_suffix('s')?.parse().ok().map(Duration::from_secs)
}

#[must_use]
pub fn slow(report: &str, limit: Duration) -> Vec<String> {
    let cases = report.lines().map(str::trim_start).filter(|line| line.starts_with(CASE));
    let every: Option<Vec<Timed>> = cases.map(timed).collect();
    let Some(mut all) = every.filter(|tests| !tests.is_empty()) else { return vec![UNTIMED.to_owned()] };
    all.retain(|test| test.took.saturating_mul(SHARE) > limit);
    all.sort_by(|one, other| other.took.cmp(&one.took).then_with(|| one.name.cmp(&other.name)));
    let told = |test: Timed| {
        format!("{} took {:.1} of its {} seconds, {SLOW}", test.name, test.took.as_secs_f64(), limit.as_secs())
    };
    all.into_iter().map(told).collect()
}

fn report(root: &Path) -> PathBuf {
    root.join(TIMES)
}

pub fn clear(root: &Path) -> io::Result<()> {
    match fs::remove_file(report(root)) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let read =
        |path: &Path| fs::read_to_string(path).map_err(|error| format!("{} cannot be read: {error}", path.display()));
    match (read(&root.join(RUNNER)), read(&report(root))) {
        (Ok(config), Ok(report)) => {
            limit(&config).map_or_else(|| vec![LIMITLESS.to_owned()], |limit| slow(&report, limit))
        }
        (config, report) => [config.err(), report.err()].into_iter().flatten().collect(),
    }
}
