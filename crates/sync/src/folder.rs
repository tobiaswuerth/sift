use std::fs::{self, DirEntry, File, FileType, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use sift_core::num::far;
use sift_store::catalog::Stamp;
use sift_store::disk::checked_read;
use sift_store::failure::Failure;

use crate::source::{Extract, Listed, Listing, Source};

pub struct Folder {
    root: PathBuf,
}

impl Folder {
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn present(root: &std::path::Path) -> Result<(), Failure> {
        if checked_read(fs::metadata(root), root)?.is_dir() {
            Ok(())
        } else {
            Err(Failure::Refused { path: root.to_owned(), reason: "is a file, not a folder".to_owned() })
        }
    }

    pub fn apart(root: &Path, own: &Path) -> Result<(), Failure> {
        checked_read(fs::canonicalize(root), root)?;
        settled(own)?;
        if Self::overlaps(root, own) {
            let reason = format!("overlaps sift's own folder {}, whose files a collection cannot index", own.display());
            return Err(Failure::Refused { path: root.to_owned(), reason });
        }
        Ok(())
    }

    #[must_use]
    pub fn overlaps(root: &Path, own: &Path) -> bool {
        let around = |real: &Path, owned: &Path| real.starts_with(owned) || owned.starts_with(real);
        fs::canonicalize(root).is_ok_and(|real| settled(own).is_ok_and(|owned| around(&real, &owned)))
    }

    #[must_use]
    pub fn same(one: &Path, other: &Path) -> bool {
        one == other || fs::canonicalize(one).is_ok_and(|real| fs::canonicalize(other).is_ok_and(|found| real == found))
    }
}

fn settled(path: &Path) -> Result<PathBuf, Failure> {
    let found = checked_read(fs::canonicalize(path), path);
    let (Err(Failure::Missing(_)), Some(parent), Some(leaf)) = (&found, path.parent(), path.file_name()) else {
        return found;
    };
    Ok(settled(parent)?.join(leaf))
}

impl Source for Folder {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let path = self.root.join(folder);
        let mut listing = Listing::default();
        for entry in checked_read(fs::read_dir(&path), &path)? {
            let entry = checked_read(entry, &path)?;
            let kind = checked_read(entry.file_type(), &path)?;
            if kind.is_dir() || kind.is_file() {
                sort(&mut listing, &entry, kind, &path)?;
            }
        }
        Ok(listing)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let path = self.root.join(path);
        let mut file = checked_read(File::open(&path), &path)?;
        let left = checked_read(file.metadata(), &path)?.len().saturating_sub(from);
        checked_read(file.seek(SeekFrom::Start(from)), &path)?;
        let mut bytes = Vec::with_capacity(far(most.min(left)));
        checked_read(file.by_ref().take(most).read_to_end(&mut bytes), &path)?;
        let stamp = stamp(&checked_read(file.metadata(), &path)?, &path)?;
        Ok(Extract { bytes, stamp })
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        Some(self.root.join(path))
    }
}

fn sort(listing: &mut Listing, entry: &DirEntry, kind: FileType, path: &Path) -> Result<(), Failure> {
    let name = match entry.file_name().into_string() {
        Ok(name) => name,
        Err(raw) => {
            listing.unnamed.push(raw.to_string_lossy().into_owned());
            return Ok(());
        }
    };
    if kind.is_dir() {
        listing.folders.push(name);
    } else {
        let found = checked_read(entry.metadata(), path)?;
        let Stamp { size, changed } = stamp(&found, path)?;
        listing.files.push(Listed { name, size, changed });
    }
    Ok(())
}

fn stamp(found: &Metadata, path: &Path) -> Result<Stamp, Failure> {
    let time = checked_read(found.modified(), path)?;
    let changed =
        time.duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_nanos()).unwrap_or(u64::MAX));
    Ok(Stamp { size: found.len(), changed })
}
