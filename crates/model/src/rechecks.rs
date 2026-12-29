use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::{DRAFT, Files, promote};

use crate::checks::{CheckRecords, RecordKept, contents_at};
use crate::unfit::Unfit;

pub const RECHECK_AFTER: Duration = Duration::from_hours(24);
const RECORD_FIELDS: usize = 3;
const STILL_TRUSTED: &str = "and the record of its last check could not be removed, so a load still trusts it";

pub struct PackageAltered {
    pub folder: PathBuf,
    pub why: String,
}

pub struct Rechecking<'a> {
    pub files: &'a dyn Files,
    pub records: &'a CheckRecords,
    pub pace: &'a (dyn Fn() -> Deadline + 'a),
}

struct PackageRecorded<'a> {
    folder: &'a Path,
    named: ContentHash,
    listed: Vec<&'a str>,
}

fn recorded(text: &str) -> Option<PackageRecorded<'_>> {
    let mut lines = text.lines();
    let folder = Path::new(lines.next()?);
    let named = ContentHash::parsed(lines.next()?)?;
    let listed = lines.skip(1).filter_map(|line| line.splitn(RECORD_FIELDS, ' ').nth(RECORD_FIELDS - 1)).collect();
    Some(PackageRecorded { folder, named, listed })
}

impl Rechecking<'_> {
    fn due(&self, kept: &RecordKept) -> Result<bool, Failure> {
        let written = Duration::from_nanos(self.files.changed(&kept.place)?);
        Ok((self.records.calendar)().saturating_sub(written) >= RECHECK_AFTER)
    }

    fn renew(&self, kept: &RecordKept) -> Result<(), Failure> {
        let draft = kept.place.with_added_extension(self.stamp()).with_added_extension(DRAFT);
        promote(self.files, &draft, &kept.place, kept.text.as_bytes())
    }

    fn stamp(&self) -> String {
        (self.records.calendar)().as_nanos().to_string()
    }

    fn altered(&self, package: &PackageRecorded<'_>, found: &ContentHash) -> PackageAltered {
        let unfit = Unfit::Altered { named: package.named.to_string(), found: found.to_string() };
        let why = match self.records.forget(self.files, package.folder) {
            Ok(()) => unfit.to_string(),
            Err(failure) => format!("{unfit}, {STILL_TRUSTED}: {failure}"),
        };
        PackageAltered { folder: package.folder.to_owned(), why }
    }

    fn look(&self, kept: &RecordKept) -> Result<Option<PackageAltered>, Failure> {
        let Some(package) = recorded(&kept.text) else { return Ok(None) };
        if !self.due(kept)? {
            return Ok(None);
        }
        let found = match contents_at(self.files, package.folder, &package.listed, self.pace) {
            Err(Failure::Missing(_)) => return self.records.forget(self.files, package.folder).map(|()| None),
            found => found?,
        };
        if found == package.named {
            return self.renew(kept).map(|()| None);
        }
        Ok(Some(self.altered(&package, &found)))
    }

    pub fn run(&self, tell: &mut dyn FnMut(PackageAltered)) -> Result<(), Failure> {
        for kept in self.records.kept(self.files, (self.pace)())? {
            match self.look(&kept) {
                Ok(altered) => altered.into_iter().for_each(&mut *tell),
                Err(late @ Failure::Late(_)) => return Err(late),
                Err(failure) => (self.records.told)(&kept.place, &failure),
            }
        }
        Ok(())
    }
}
