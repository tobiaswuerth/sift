use std::collections::{BTreeMap, BTreeSet, HashSet};

use sift_convert::PageRead;
use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageToRead, ReadingCause};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_index::frames::{restored, squeezed};
use sift_index::snapshot::Snapshot;
use sift_proto::reading::MOST_PAGE_TEXT;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::records::{PageOutcome, PageRecord};

use crate::within::{file_of, of_record, unescaped};

const MOST_HOLDERS: usize = 4;
const MOST_PLACED: u64 = 32 << 20;

pub(crate) struct PageHolder {
    pub(crate) path: String,
    pub(crate) within: String,
    pub(crate) stamp: Stamp,
}

#[derive(Default)]
pub(crate) struct ToPlace {
    contents: BTreeSet<ContentHash>,
    files: HashSet<String>,
}

#[derive(Default)]
pub(crate) struct ReadTexts {
    pub(crate) pages: BTreeMap<u32, PageRead>,
    pub(crate) placed: u64,
    pub(crate) left_out: u64,
}

impl ToPlace {
    pub(crate) fn gathered(snapshot: &Snapshot, io: Io<'_>) -> Result<Self, Failure> {
        let mut to_place = Self::default();
        if snapshot.manifest().totals.to_place.documents == 0 {
            return Ok(to_place);
        }
        snapshot.pages().documents(io, &mut |row| {
            to_place.contents.extend((row.to_place() > 0).then_some(row.content));
            Ok(true)
        })?;
        for content in &to_place.contents {
            to_place.files.extend(holders(snapshot, io, content)?.into_iter().map(|holder| holder.path));
        }
        Ok(to_place)
    }

    pub(crate) fn file(&self, path: &str) -> bool {
        self.files.contains(path)
    }

    pub(crate) fn content(&self, content: &ContentHash) -> bool {
        self.contents.contains(content)
    }

    pub(crate) fn lacks(&self, snapshot: &Snapshot, io: Io<'_>, content: &ContentHash) -> Result<bool, Failure> {
        let row = if self.content(content) { snapshot.pages().document(io, content)? } else { None };
        Ok(row.is_some_and(|row| row.to_place() > 0))
    }
}

pub(crate) fn holders(snapshot: &Snapshot, io: Io<'_>, content: &ContentHash) -> Result<Vec<PageHolder>, Failure> {
    let mut holders = Vec::new();
    for address in snapshot.catalog().holders(io, content, MOST_HOLDERS)? {
        let Some(entry) = snapshot.catalog().get(io, &address)? else { continue };
        let path = file_of(&entry).to_owned();
        let file = if of_record(&entry) { snapshot.catalog().get(io, &path)? } else { Some(entry) };
        let within = address.get(path.len().saturating_add(1)..).map_or_else(String::new, unescaped);
        let stamp = file.and_then(|file| file.state.stamp());
        holders.extend(stamp.map(|stamp| PageHolder { path, within, stamp }));
    }
    Ok(holders)
}

pub(crate) fn packed(text: &str) -> Result<Vec<u8>, Failure> {
    let mut writer = Writer::default();
    writer.number(wide(text.len()));
    writer.raw(&squeezed(text.as_bytes())?);
    Ok(writer.finish())
}

pub(crate) fn read_texts(
    snapshot: &Snapshot,
    io: Io<'_>,
    content: &ContentHash,
    to_read: &[PageToRead],
) -> Result<ReadTexts, Failure> {
    let (mut texts, mut room) = (ReadTexts::default(), MOST_PLACED);
    let asked: BTreeMap<u32, ReadingCause> = to_read.iter().map(|page| (page.number, page.cause)).collect();
    for PageRecord { key, outcome, .. } in snapshot.pages().records(io, content)? {
        let (Some(cause), PageOutcome::Read { end, .. }) = (asked.get(&key.page).filter(|_| key.part == 0), outcome)
        else {
            continue;
        };
        texts.placed = texts.placed.saturating_add(1);
        let text = snapshot.pages().text(io, &key, unpacked)?.unwrap_or_default();
        match room.checked_sub(wide(text.len())) {
            Some(left) => {
                room = left;
                texts.pages.insert(key.page, PageRead { cause: *cause, end, text });
            }
            None => texts.left_out = texts.left_out.saturating_add(1),
        }
    }
    Ok(texts)
}

fn unpacked(packed: &[u8]) -> Result<String, Damaged> {
    let mut reader = Reader::new(packed);
    let length = reader.number()?;
    if length > MOST_PAGE_TEXT {
        return Err(Damaged);
    }
    String::from_utf8(restored(reader.rest(), length)?).map_err(|_encoding| Damaged)
}
