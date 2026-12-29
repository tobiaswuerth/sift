use std::collections::HashSet;

use sift_core::hash::ContentHash;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::records::PagedDocument;

use crate::plan::PageReaders;
use crate::within::file_of;

const FILES_READ_FOR_ONE_CONTENT: usize = 4;

#[derive(Default)]
pub(crate) struct OwedPages {
    readers: Option<ContentHash>,
    files: HashSet<String>,
}

impl OwedPages {
    pub(crate) fn to(snapshot: &Snapshot, io: Io<'_>, readers: Option<&PageReaders>) -> Result<Self, Failure> {
        let Some(readers) = readers else { return Ok(Self::default()) };
        let mut owed = Self { readers: readers.identity(), files: HashSet::new() };
        let totals = snapshot.manifest().totals;
        if totals.owed.documents == 0 && totals.refused == 0 {
            return Ok(owed);
        }
        let mut files = HashSet::new();
        snapshot.pages().documents(io, &mut |row| {
            let wanted = if owed.owes(&row) { FILES_READ_FOR_ONE_CONTENT } else { 0 };
            for address in snapshot.catalog().holders(io, &row.content, wanted)? {
                let entry = snapshot.catalog().get(io, &address)?;
                files.extend(entry.map(|entry| file_of(&entry).to_owned()));
            }
            Ok(true)
        })?;
        owed.files = files;
        Ok(owed)
    }

    fn owes(&self, row: &PagedDocument) -> bool {
        let another = |refused_by: ContentHash| self.readers.is_some_and(|now| now != refused_by);
        row.owed > 0 || row.refused_by.is_some_and(another)
    }

    pub(crate) fn file(&self, path: &str) -> bool {
        self.files.contains(path)
    }

    pub(crate) fn still(&self, snapshot: &Snapshot, io: Io<'_>, content: &ContentHash) -> Result<bool, Failure> {
        let held = snapshot.holds().document(io, content)?.is_some();
        let row = snapshot.pages().document(io, content)?;
        Ok(row.map_or(held, |row| (held || self.readers.is_some()) && self.owes(&row)))
    }
}
