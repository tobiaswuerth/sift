use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::children::TURN_ABOVE;
use crate::files::{git_folder, replace};
use crate::holds::{shared, whole};
use crate::queue::{self, Position, advanced};
use crate::waits;

pub trait Clock {
    fn now(&self) -> Duration;
    fn rest(&self, span: Duration);
}

pub struct Wall;

impl Clock for Wall {
    fn now(&self) -> Duration {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
    }

    fn rest(&self, span: Duration) {
        std::thread::sleep(span);
    }
}

struct Unit {
    least: Duration,
    size: Duration,
    name: &'static str,
}

const UNITS: &[Unit] = &[
    Unit { least: Duration::from_hours(48), size: Duration::from_hours(24), name: "days" },
    Unit { least: Duration::from_hours(2), size: Duration::from_hours(1), name: "h" },
    Unit { least: Duration::from_mins(2), size: Duration::from_mins(1), name: "min" },
];

#[must_use]
pub fn spoken(span: Duration) -> String {
    let seconds = span.as_secs();
    let unit = UNITS.iter().find(|unit| span >= unit.least);
    unit.map_or_else(
        || format!("{seconds} s"),
        |unit| format!("{} {}", seconds.checked_div(unit.size.as_secs()).unwrap_or_default(), unit.name),
    )
}

pub const PATIENCE: Duration = Duration::from_mins(40);
pub const GLANCE: Duration = Duration::from_secs(5);
pub const UNSAID: &str = "a run that has not said what it is";
pub const ENDED_ABOVE: &str = "this run was started under a run that held the turn of this repository, and that run \
                               does not hold it now: start it by itself";
const TURN_FOLDER: &str = "sift-turn";
const RECORD: &str = "holder";
const CHILDREN: &str = "started";

#[derive(Debug, PartialEq, Eq)]
pub struct Holder {
    pub run: String,
    pub checkout: String,
    pub process: u32,
    pub since: Duration,
}

impl Holder {
    #[must_use]
    pub fn written(&self) -> String {
        format!("{}\n{}\n{}\n{}\n", self.run, self.checkout, self.process, self.since.as_secs())
    }

    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let run = lines.next()?.to_owned();
        let checkout = lines.next()?.to_owned();
        let process = lines.next()?.parse().ok()?;
        let since = Duration::from_secs(lines.next()?.parse().ok()?);
        Some(Self { run, checkout, process, since })
    }

    #[must_use]
    pub fn told(&self, now: Duration) -> String {
        let held = spoken(now.saturating_sub(self.since));
        format!("`cargo xtask {}` in {} (process {}), for {held}", self.run, self.checkout, self.process)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Above {
    pub process: u32,
    pub since: Duration,
    pub record: PathBuf,
}

impl Above {
    #[must_use]
    pub fn read(said: &str) -> Option<Self> {
        let mut parts = said.splitn(3, ' ');
        let process = parts.next()?.parse().ok()?;
        let since = Duration::from_secs(parts.next()?.parse().ok()?);
        Some(Self { process, since, record: PathBuf::from(parts.next()?) })
    }

    #[must_use]
    pub fn told(&self, record: &str) -> String {
        format!("{} {} {record}", self.process, self.since.as_secs())
    }

    fn holds(&self, folder: &Path) -> io::Result<bool> {
        let named = |holder: &Holder| holder.process == self.process && holder.since == self.since;
        let recorded = recorded(&folder.join(RECORD)).is_some_and(|holder| named(&holder));
        Ok(recorded && queue::taken(folder)?)
    }
}

pub struct Asked<'a> {
    pub root: &'a Path,
    pub run: &'a str,
    pub clock: &'a dyn Clock,
    pub above: Option<&'a Above>,
}

struct Held {
    place: Position,
    record: PathBuf,
}

pub struct Turn {
    held: Option<Held>,
}

impl Turn {
    pub fn end(self) -> io::Result<()> {
        let Some(held) = self.held else { return Ok(()) };
        let removed = fs::remove_file(&held.record);
        held.place.leave();
        removed
    }
}

fn folder(root: &Path) -> io::Result<PathBuf> {
    Ok(git_folder(root)?.join(TURN_FOLDER))
}

pub fn record(root: &Path) -> io::Result<PathBuf> {
    Ok(folder(root)?.join(RECORD))
}

#[must_use]
pub fn held(root: &Path) -> Option<Above> {
    let record = record(root).ok()?;
    let holder = recorded(&record).filter(|holder| holder.process == std::process::id())?;
    Some(Above { process: holder.process, since: holder.since, record })
}

fn recorded(record: &Path) -> Option<Holder> {
    Holder::read(&fs::read_to_string(record).ok()?)
}

pub fn lent(root: &Path, command: &mut Command) -> io::Result<()> {
    let Some(own) = held(root) else { return Ok(()) };
    let started = shared(&own.record.with_file_name(CHILDREN))?;
    command.stdin(started).env(TURN_ABOVE, own.told(&own.record.to_string_lossy()));
    Ok(())
}

pub fn ended(root: &Path, command: &mut Command, limit: Duration) -> io::Result<ExitStatus> {
    lent(root, command)?;
    waits::ended(command, limit)
}

#[derive(PartialEq, Eq)]
enum Ahead {
    Unsaid,
    Holder(Holder),
    Left(Holder),
}

impl Ahead {
    fn told(&self, now: Duration) -> String {
        match self {
            Self::Unsaid => UNSAID.to_owned(),
            Self::Holder(holder) => holder.told(now),
            Self::Left(Holder { run, checkout, process, .. }) => format!(
                "the programs that `cargo xtask {run}` in {checkout} (process {process}, which was ended) left running"
            ),
        }
    }
}

fn ahead(folder: &Path, place: Option<&Position>) -> io::Result<Option<Ahead>> {
    let before = recorded(&folder.join(RECORD));
    if !place.is_some_and(Position::first) {
        return Ok(Some(before.map_or(Ahead::Unsaid, Ahead::Holder)));
    }
    let ended = whole(&folder.join(CHILDREN))?.is_some();
    Ok(before.filter(|_| !ended).map(Ahead::Left))
}

fn waited(asked: &Asked<'_>, folder: &Path, say: &mut dyn FnMut(&str)) -> io::Result<Option<Position>> {
    let wait = spoken(PATIENCE);
    let mut rested = Duration::ZERO;
    let mut told = None;
    let mut place = advanced(folder, None)?;
    while let Some(next) = ahead(folder, place.as_ref())? {
        let holder = next.told(asked.clock.now());
        if told.as_ref() != Some(&next) {
            say(&format!("waiting up to {wait} for the turn of this repository, held by {holder}"));
            rested = Duration::ZERO;
        } else if rested >= PATIENCE {
            say(&format!(
                "the turn of this repository is still held after a wait of {wait}, by {holder}: run this again when \
                 it has ended"
            ));
            return Ok(None);
        }
        told = Some(next);
        asked.clock.rest(GLANCE);
        rested = rested.saturating_add(GLANCE);
        place = advanced(folder, place)?;
    }
    Ok(place)
}

fn claimed(asked: &Asked<'_>, folder: &Path, say: &mut dyn FnMut(&str)) -> io::Result<Option<Turn>> {
    fs::create_dir_all(folder)?;
    let Some(place) = waited(asked, folder, say)? else { return Ok(None) };
    let holder = Holder {
        run: asked.run.to_owned(),
        checkout: asked.root.display().to_string(),
        process: std::process::id(),
        since: asked.clock.now(),
    };
    let record = folder.join(RECORD);
    replace(&record, holder.written().as_bytes())?;
    Ok(Some(Turn { held: Some(Held { place, record }) }))
}

fn entered(asked: &Asked<'_>, say: &mut dyn FnMut(&str)) -> io::Result<Option<Turn>> {
    let folder = folder(asked.root)?;
    let Some(above) = asked.above else { return claimed(asked, &folder, say) };
    if above.holds(&folder)? {
        return Ok(Some(Turn { held: None }));
    }
    if above.record == folder.join(RECORD) {
        say(ENDED_ABOVE);
        return Ok(None);
    }
    claimed(asked, &folder, say)
}

pub fn taken(asked: &Asked<'_>, say: &mut dyn FnMut(&str)) -> Option<Turn> {
    if asked.above.is_some_and(|above| *above == Above::default()) {
        say(ENDED_ABOVE);
        return None;
    }
    entered(asked, say).unwrap_or_else(|error| {
        say(&format!("the turn of this repository cannot be taken: {error}"));
        None
    })
}

pub fn alone(asked: &Asked<'_>, say: &mut dyn FnMut(&str), act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> bool {
    let Some(turn) = taken(asked, say) else { return false };
    let green = act(say);
    match turn.end() {
        Ok(()) => green,
        Err(error) => {
            say(&format!("the turn of this repository could not be given back: {error}"));
            false
        }
    }
}
