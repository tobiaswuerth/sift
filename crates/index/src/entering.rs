use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_store::catalog::{Catalog, Entry};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::hold_changes::{HoldChanges, HoldsBefore, RowsEntering, WrittenHolds};
use sift_store::hold_layer::HoldLayerWriter;
use sift_store::holds::{Holds, NewHold, folded_over, layers_named, lists};
use sift_store::layer::LayerWriter;
use sift_store::manifest::{HeldLayer, Layered, Manifest, catalog_name, held_name, pages_name};
use sift_store::page_layer::PageLayerWriter;
use sift_store::pages::{PageNeeds, Pages};
use sift_store::readings::{PictureReading, ReadingKey};
use sift_store::records::{PageRecord, PagedDocument};
use sift_store::spool::peak;

use crate::collection::Collection;
use crate::snapshot::Snapshot;
use crate::stacking::{FoldEnd, StackFold, folded, replaced, written};

#[derive(Clone, Copy)]
pub struct Entering<'a> {
    pub rows: &'a [Entry],
    pub contents: &'a HashSet<ContentHash>,
    pub holds: &'a HoldChanges,
}

pub type PicturesRead<'a> = dyn Fn(&BTreeSet<ContentHash>) -> Vec<PictureReading> + 'a;

#[derive(Clone, Copy)]
pub struct ReadingsMade<'a> {
    pub pictures: &'a BTreeSet<ContentHash>,
    pub of: &'a PicturesRead<'a>,
}

pub struct PagesEntering<'a> {
    pub documents: &'a [PagedDocument],
    pub records: &'a [PageRecord],
    pub readings: ReadingsMade<'a>,
}

pub struct AfterEntry {
    catalog: Catalog,
    holds: Holds,
    pages_before: Pages,
}

pub type RoomAsked<'a> = dyn FnMut(u64) -> Result<bool, Failure> + 'a;
type ContentCarried<'a> = dyn FnMut(&ContentHash) -> Result<bool, Failure> + 'a;

impl AfterEntry {
    #[must_use]
    pub const fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn enter_pages(
        &self,
        collection: &Collection,
        entering: &PagesEntering<'_>,
        manifest: &mut Manifest,
    ) -> Result<Vec<ReadingKey>, Failure> {
        let PagesEntering { documents, records, readings } = *entering;
        let shown: BTreeSet<&ContentHash> = records.iter().filter_map(PageRecord::picture).collect();
        let needed = (readings.of)(&pictures_awaited(collection.working(), &self.holds, &shown, readings.pictures)?);
        let layer = written(collection, pages_name, |writer: &mut PageLayerWriter<'_>| {
            documents.iter().try_for_each(|document| writer.note(document))?;
            records.iter().try_for_each(|record| writer.keep(record))?;
            needed.iter().try_for_each(|reading| writer.keep_reading(reading))
        })?;
        manifest.pages.extend(layer);
        Ok(needed.into_iter().map(|reading| reading.key).collect())
    }

    pub fn fold_pages(
        &self,
        collection: &Collection,
        manifest: &mut Manifest,
        carried: &mut ContentCarried<'_>,
    ) -> Result<(), Failure> {
        if manifest.lacking {
            return Ok(());
        }
        let (bulk, mut needs) = (collection.bulk(), PageNeeds { carried, holds: &self.holds });
        let pages = Pages::open(collection.working(), collection.folder(), &manifest.pages, &self.pages_before)?;
        let by = StackFold {
            due: Pages::due,
            reopen: |io, folder, now, known| Pages::open(io, folder, &now.pages, known),
            replace: &|now, from, by| replaced(&mut now.pages, pages_name, from, by),
            fold: &mut |stack, from| {
                written(collection, pages_name, |writer: &mut PageLayerWriter<'_>| {
                    stack.fold(bulk, from, &mut needs, writer)
                })
                .map(FoldEnd::Written)
            },
        };
        folded(collection, pages, manifest, by).map(drop)
    }

    pub fn fold(
        self,
        collection: &Collection,
        manifest: &mut Manifest,
        room: &mut RoomAsked<'_>,
    ) -> Result<(), Failure> {
        let standing = Cell::new(0);
        let by = StackFold {
            due: Holds::due,
            reopen: Holds::open,
            replace: &|now, from, by| {
                let layer = by.map(|layer| HeldLayer { layer, standing: standing.get() });
                folded_over(&mut now.holds, from, layer).into_iter().map(held_name).collect()
            },
            fold: &mut |stack, from| {
                if !room(peak(bytes_from(&layers_named(stack), from)))? {
                    return Ok(FoldEnd::WithoutRoom);
                }
                written(collection, held_name, |writer: &mut HoldLayerWriter<'_>| {
                    stack.fold(collection.bulk(), from, writer)?;
                    standing.set(writer.holding());
                    Ok(())
                })
                .map(FoldEnd::Written)
            },
        };
        folded(collection, self.holds, manifest, by)?;
        fold_catalog(collection, self.catalog, manifest)
    }
}

fn fold_catalog(collection: &Collection, catalog: Catalog, manifest: &mut Manifest) -> Result<(), Failure> {
    let by = StackFold {
        due: Catalog::due,
        reopen: |io, folder, now, known| Catalog::open(io, folder, &now.catalogs, known),
        replace: &|now, from, by| replaced(&mut now.catalogs, catalog_name, from, by),
        fold: &mut |stack, from| {
            written(collection, catalog_name, |writer: &mut LayerWriter<'_>| {
                stack.fold(collection.bulk(), from, &mut |entry| writer.add(entry))
            })
            .map(FoldEnd::Written)
        },
    };
    folded(collection, catalog, manifest, by).map(drop)
}

pub fn pictures_awaited(
    io: Io<'_>,
    holds: &Holds,
    shown: &BTreeSet<&ContentHash>,
    pictures: &BTreeSet<ContentHash>,
) -> Result<BTreeSet<ContentHash>, Failure> {
    let mut awaited = BTreeSet::new();
    for picture in pictures {
        if shown.contains(picture) || lists(io, holds, picture)? {
            awaited.insert(*picture);
        }
    }
    Ok(awaited)
}

fn bytes_from(named: &[Layered], from: usize) -> u64 {
    named.iter().skip(from).map(|layer| layer.imprint.length).fold(0, u64::saturating_add)
}

pub fn write_holds(
    collection: &Collection,
    holds: &BTreeMap<ContentHash, NewHold>,
) -> Result<Option<WrittenHolds>, Failure> {
    let layer = written(collection, held_name, |writer: &mut HoldLayerWriter<'_>| {
        holds.values().try_for_each(|hold| writer.hold(hold))
    })?;
    let pages = || holds.iter().map(|(content, hold)| (*content, wide(hold.pages.listed.len()))).collect();
    Ok(layer.map(|layer| WrittenHolds { layer, pages: pages() }))
}

pub fn enter(
    collection: &Collection,
    before: &Snapshot,
    entering: &Entering<'_>,
    manifest: &mut Manifest,
) -> Result<AfterEntry, Failure> {
    let (io, folder, Entering { rows, contents, holds }) = (collection.working(), collection.folder(), *entering);
    if !rows.is_empty() {
        let layer = written(collection, catalog_name, |writer: &mut LayerWriter<'_>| {
            rows.iter().try_for_each(|row| writer.add(row.clone()))
        })?;
        manifest.catalogs.extend(layer);
    }
    let known = HoldsBefore { io, catalog: before.catalog(), holds: before.holds() };
    let step = holds.beside(&known, RowsEntering { rows, contents })?;
    if !step.is_empty() {
        let layer = written(collection, held_name, |writer: &mut HoldLayerWriter<'_>| step.write(writer))?;
        step.record(layer, manifest);
    }
    Ok(AfterEntry {
        catalog: Catalog::open(io, folder, &manifest.catalogs, before.catalog())?,
        holds: Holds::open(io, folder, manifest, before.holds())?,
        pages_before: before.pages().clone(),
    })
}
