use std::fs::{self, File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use sift_store::disk::checked;
use sift_store::failure::Failure;

use crate::source::{Listed, Listing, Source};

pub struct Folder {
    root: PathBuf,
}

impl Folder {
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn present(root: &std::path::Path) -> Result<(), Failure> {
        if checked(fs::metadata(root), root)?.is_dir() {
            Ok(())
        } else {
            Err(Failure::Refused { path: root.to_owned(), reason: "is a file, not a folder".to_owned() })
        }
    }

    /// Refuses a root that holds `own`, sift's own folder, or lies inside it: sift's files would be read as sources.
    pub fn apart(root: &Path, own: &Path) -> Result<(), Failure> {
        let (real, owned) = (checked(fs::canonicalize(root), root)?, checked(fs::canonicalize(own), own)?);
        if real.starts_with(&owned) || owned.starts_with(&real) {
            let reason = format!("overlaps sift's own folder {}, whose files a collection cannot index", own.display());
            return Err(Failure::Refused { path: root.to_owned(), reason });
        }
        Ok(())
    }
}

impl Source for Folder {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let path = self.root.join(folder);
        let mut listing = Listing::default();
        for entry in checked(fs::read_dir(&path), &path)? {
            let entry = checked(entry, &path)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = checked(entry.file_type(), &path)?;
            if kind.is_dir() {
                listing.folders.push(name);
            } else if kind.is_file() {
                let found = checked(entry.metadata(), &path)?;
                listing.files.push(Listed { name, size: found.len(), changed: changed(&found) });
            }
        }
        Ok(listing)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Vec<u8>, Failure> {
        let path = self.root.join(path);
        let mut file = checked(File::open(&path), &path)?;
        checked(file.seek(SeekFrom::Start(from)), &path)?;
        let mut bytes = Vec::new();
        checked(file.take(most).read_to_end(&mut bytes), &path)?;
        Ok(bytes)
    }
}

fn changed(found: &Metadata) -> u64 {
    let since = found.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    since.map_or(0, |since| u64::try_from(since.as_nanos()).unwrap_or(u64::MAX))
}
