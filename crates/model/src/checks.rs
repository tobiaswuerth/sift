use std::iter::once;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_store::catalog::Stamp;
use sift_store::clock::Calendar;
use sift_store::failure::Failure;
use sift_store::files::{DRAFT, Files, clear, promote};

use crate::formula::RECIPE_FILE;
use crate::reading::{Pace, hashed_at};
use crate::unfit::Unfit;

pub const MOST_CHECK_RECORDS: usize = 64;
pub const CLEARLY_OLDER: Duration = Duration::from_secs(3);
const CHECK_RECORD: &str = "check";
const MOST_FOLDER_LINE: u64 = 64 << 10;
const MOST_RECORD: u64 = 1 << 20;

pub type CheckTold = Box<dyn Fn(&Path, &Failure) + Send + Sync>;

pub struct CheckRecords {
    pub folder: PathBuf,
    pub calendar: Calendar,
    pub told: CheckTold,
}

#[derive(Clone, Copy)]
pub enum Trust<'a> {
    Name,
    Contents,
    Recorded(&'a CheckRecords),
}

struct PackageRead<'a> {
    files: &'a dyn Files,
    folder: &'a Path,
    listed: &'a [&'a str],
    deadline: Deadline,
}

struct CheckRecord {
    place: PathBuf,
    draft: PathBuf,
    text: String,
}

pub(crate) struct RecordKept {
    pub(crate) place: PathBuf,
    pub(crate) text: String,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct RecordBeside {
    changed: u64,
    place: PathBuf,
}

fn record_at(files: &dyn Files, place: PathBuf, deadline: Deadline) -> Result<RecordKept, Failure> {
    let length = files.length(&place)?.min(MOST_RECORD);
    let text = String::from_utf8_lossy(&files.read(&place, 0, length, deadline)?).into_owned();
    Ok(RecordKept { place, text })
}

impl CheckRecords {
    fn place(&self, package: &Path) -> PathBuf {
        let named = ContentHash::of(package.as_os_str().as_encoded_bytes()).to_string();
        self.folder.join(named).with_extension(CHECK_RECORD)
    }

    pub(crate) fn kept(&self, files: &dyn Files, deadline: Deadline) -> Result<Vec<RecordKept>, Failure> {
        let mut kept = Vec::new();
        for name in files.list(&self.folder)?.iter().filter(|name| of_a_check(name) && name.ends_with(CHECK_RECORD)) {
            match record_at(files, self.folder.join(name), deadline) {
                Err(Failure::Missing(_)) => {}
                record => kept.push(record?),
            }
        }
        Ok(kept)
    }

    pub fn forget(&self, files: &dyn Files, package: &Path) -> Result<(), Failure> {
        let place = self.place(package);
        let cleared = clear(files, &place);
        if cleared.is_err() && files.length(&place).is_err() { Ok(()) } else { cleared }
    }

    fn make_room(&self, read: &PackageRead<'_>, own: &Path) {
        let Ok(names) = read.files.list(&self.folder) else { return };
        let mut beside = Vec::new();
        for place in names.iter().filter(|name| of_a_check(name)).map(|name| self.folder.join(name)) {
            if place == own {
                continue;
            }
            if let Ok(Some(record)) = read.beside(place) {
                beside.push(record);
            }
        }
        beside.sort_unstable();
        let over = beside.len().saturating_add(1).saturating_sub(MOST_CHECK_RECORDS);
        for record in beside.iter().take(over) {
            discard(read.files, &record.place);
        }
    }
}

impl PackageRead<'_> {
    fn check(&self) -> Result<(), Unfit> {
        let (name, found) =
            (named(self.folder)?, named_by_contents(self.files, self.folder, self.listed, self.deadline)?);
        if found == name {
            return Ok(());
        }
        Err(Unfit::Altered { named: name.to_string(), found: found.to_string() })
    }

    fn check_once(&self, records: &CheckRecords) -> Result<(), Unfit> {
        let begun = (records.calendar)();
        let stamps = self.stamps()?;
        let record = self.record(records, &stamps, begun);
        if matches!(self.stands(&record), Ok(true)) {
            return Ok(());
        }
        self.check()?;
        if settled(&stamps, begun) && self.stamps()? == stamps {
            records.make_room(self, &record.place);
            if let Err(failure) = self.keep(&record) {
                (records.told)(self.folder, &failure);
            }
        }
        Ok(())
    }

    fn stamps(&self) -> Result<Vec<Stamp>, Failure> {
        let stamp = |file| {
            let path = self.folder.join(file);
            Ok(Stamp { size: self.files.length(&path)?, changed: self.files.changed(&path)? })
        };
        self.checked().map(stamp).collect()
    }

    fn checked(&self) -> impl Iterator<Item = &str> {
        once(RECIPE_FILE).chain(self.listed.iter().copied())
    }

    fn record(&self, records: &CheckRecords, stamps: &[Stamp], begun: Duration) -> CheckRecord {
        let place = records.place(self.folder);
        let draft = place.with_added_extension(begun.as_nanos().to_string()).with_added_extension(DRAFT);
        let folder = self.folder.to_string_lossy();
        let name = self.folder.file_name().unwrap_or_default().to_string_lossy();
        let stamped = |(file, stamp): (&str, &Stamp)| format!("{} {} {file}\n", stamp.size, stamp.changed);
        let files: String = self.checked().zip(stamps).map(stamped).collect();
        CheckRecord { place, draft, text: format!("{folder}\n{name}\n{files}") }
    }

    fn stands(&self, record: &CheckRecord) -> Result<bool, Failure> {
        let (length, wanted) = (self.files.length(&record.place)?, record.text.as_bytes());
        Ok(length == wide(wanted.len()) && self.files.read(&record.place, 0, length, self.deadline)? == wanted)
    }

    fn keep(&self, record: &CheckRecord) -> Result<(), Failure> {
        let Err(failure) = promote(self.files, &record.draft, &record.place, record.text.as_bytes()) else {
            return Ok(());
        };
        discard(self.files, &record.draft);
        if matches!(self.stands(record), Ok(true)) { Ok(()) } else { Err(failure) }
    }

    fn beside(&self, place: PathBuf) -> Result<Option<RecordBeside>, Failure> {
        let length = self.files.length(&place)?.min(MOST_FOLDER_LINE);
        let begun = self.files.read(&place, 0, length, self.deadline)?;
        let begun = String::from_utf8_lossy(&begun);
        let folder = begun.lines().next().unwrap_or_default();
        let recipe = self.files.length(&Path::new(folder).join(RECIPE_FILE));
        let unwritten = length == 0 && place.extension().is_some_and(|ending| ending == DRAFT);
        if !unwritten && (folder.is_empty() || matches!(recipe, Err(Failure::Missing(_)))) {
            return clear(self.files, &place).map(|()| None);
        }
        Ok(Some(RecordBeside { changed: self.files.changed(&place)?, place }))
    }
}

fn discard(files: &dyn Files, record: &Path) {
    drop(clear(files, record));
}

pub(crate) fn require_trust(
    trust: Trust<'_>,
    files: &dyn Files,
    folder: &Path,
    listed: &[&str],
    deadline: Deadline,
) -> Result<(), Unfit> {
    let read = PackageRead { files, folder, listed, deadline };
    match trust {
        Trust::Name => Ok(()),
        Trust::Recorded(records) if folder.is_absolute() => read.check_once(records),
        Trust::Recorded(_) | Trust::Contents => read.check(),
    }
}

pub(crate) fn named(folder: &Path) -> Result<ContentHash, Unfit> {
    let text = folder.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    ContentHash::parsed(&text).ok_or(Unfit::Name(text))
}

pub(crate) fn named_by_contents(
    files: &dyn Files,
    folder: &Path,
    listed: &[&str],
    deadline: Deadline,
) -> Result<ContentHash, Unfit> {
    Ok(contents_at(files, folder, listed, &|| deadline)?)
}

pub(crate) fn contents_at(
    files: &dyn Files,
    folder: &Path,
    listed: &[&str],
    pace: &Pace<'_>,
) -> Result<ContentHash, Failure> {
    let mut hashing = Hashing::default();
    for file in once(RECIPE_FILE).chain(listed.iter().copied()) {
        hashing.add(hashed_at(files, &folder.join(file), pace)?.bytes());
    }
    Ok(hashing.done())
}

fn settled(stamps: &[Stamp], begun: Duration) -> bool {
    let older =
        |stamp: &Stamp| stamp.changed > 0 && Duration::from_nanos(stamp.changed).saturating_add(CLEARLY_OLDER) <= begun;
    stamps.iter().all(older)
}

fn of_a_check(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    match parts.as_slice() {
        [package, CHECK_RECORD] => ContentHash::parsed(package).is_some(),
        [package, CHECK_RECORD, mark, DRAFT] => {
            ContentHash::parsed(package).is_some() && mark.bytes().all(|sign| sign.is_ascii_digit())
        }
        _ => false,
    }
}
