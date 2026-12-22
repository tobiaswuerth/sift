use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::files::{git_folder, replace};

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
const LOCK: &str = "lock";
const RECORD: &str = "holder";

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

    fn holds(&self) -> bool {
        recorded(&self.record).is_some_and(|holder| holder.process == self.process && holder.since == self.since)
    }
}

pub struct Asked<'a> {
    pub root: &'a Path,
    pub run: &'a str,
    pub clock: &'a dyn Clock,
    pub above: Option<&'a Above>,
}

struct Held {
    lock: File,
    record: PathBuf,
}

pub struct Turn {
    held: Option<Held>,
}

impl Turn {
    pub fn end(self) -> io::Result<()> {
        let Some(held) = self.held else { return Ok(()) };
        fs::remove_file(&held.record)?;
        held.lock.unlock()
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

fn free(lock: &File) -> io::Result<bool> {
    match lock.try_lock() {
        Err(TryLockError::WouldBlock) => Ok(false),
        taken => taken.map(|()| true).map_err(io::Error::from),
    }
}

fn waited(asked: &Asked<'_>, held: &Held, say: &mut dyn FnMut(&str)) -> io::Result<bool> {
    let began = asked.clock.now();
    let wait = spoken(PATIENCE);
    let mut told = false;
    while !free(&held.lock)? {
        let now = asked.clock.now();
        let holder = recorded(&held.record).map_or_else(|| UNSAID.to_owned(), |holder| holder.told(now));
        if now.saturating_sub(began) >= PATIENCE {
            say(&format!(
                "the turn of this repository is still held after a wait of {wait}, by {holder}: run this again when \
                 it has ended"
            ));
            return Ok(false);
        }
        if !told {
            say(&format!("waiting up to {wait} for the turn of this repository, held by {holder}"));
        }
        told = true;
        asked.clock.rest(GLANCE);
    }
    Ok(true)
}

fn claimed(asked: &Asked<'_>, say: &mut dyn FnMut(&str)) -> io::Result<Option<Held>> {
    let folder = folder(asked.root)?;
    fs::create_dir_all(&folder)?;
    let lock = File::options().create(true).truncate(false).write(true).open(folder.join(LOCK))?;
    let held = Held { lock, record: folder.join(RECORD) };
    if !waited(asked, &held, say)? {
        return Ok(None);
    }
    let holder = Holder {
        run: asked.run.to_owned(),
        checkout: asked.root.display().to_string(),
        process: std::process::id(),
        since: asked.clock.now(),
    };
    replace(&held.record, holder.written().as_bytes())?;
    Ok(Some(held))
}

pub fn taken(asked: &Asked<'_>, say: &mut dyn FnMut(&str)) -> Option<Turn> {
    if let Some(above) = asked.above {
        if above.holds() {
            return Some(Turn { held: None });
        }
        say(ENDED_ABOVE);
        return None;
    }
    match claimed(asked, say) {
        Ok(held) => held.map(|held| Turn { held: Some(held) }),
        Err(error) => {
            say(&format!("the turn of this repository cannot be taken: {error}"));
            None
        }
    }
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
