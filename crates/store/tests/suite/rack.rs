use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_store::catalog::{Catalog, Entry, Stamp, State};
use sift_store::failure::Failure;
use sift_store::hold_changes::{HoldChanges, HoldsBefore, RowsEntering, WrittenHolds};
use sift_store::hold_layer::HoldLayerWriter;
use sift_store::holds::{HeldPath, Holds, NewHold, folded_over};
use sift_store::manifest::{HeldLayer, Layered, Manifest, catalog_name};
use sift_store::publish::place;
use sift_testkit::catalogs::encoded;
use sift_testkit::held::{held_path, hold, pages_drawn, put_holds};
use sift_testkit::pages::unopened;
use sift_testkit::seeded::Seeded;

use crate::layering::content;
use crate::page_layers::{FOLDER, Shelf};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HeldRows {
    pub(crate) paths: BTreeMap<String, HeldPath>,
    pub(crate) documents: BTreeMap<ContentHash, NewHold>,
}

pub(crate) struct Rack {
    pub(crate) shelf: Shelf,
    pub(crate) manifest: Manifest,
    pub(crate) whole: HashSet<ContentHash>,
    next: u64,
}

pub(crate) fn picture(number: u64) -> ContentHash {
    ContentHash::of(format!("picture {number}").as_bytes())
}

pub(crate) fn scan(number: u64) -> String {
    format!("scans/größe {number:04}.pdf")
}

pub(crate) fn paths_held(held: &[(u64, u64)]) -> HoldChanges {
    let mut changes = HoldChanges::default();
    for (path, version) in held {
        changes.hold_path(held_path(&scan(*path), content(*version)));
    }
    changes
}

pub(crate) fn described(version: u64, pictures: &[u64]) -> NewHold {
    hold(content(version), &pictures.iter().map(|shown| picture(*shown)).collect::<Vec<_>>())
}

pub(crate) fn row(path: u64, state: State) -> Entry {
    Entry { path: scan(path), state }
}

pub(crate) const fn entered(stamp: Stamp, version: ContentHash) -> State {
    State::Entered { size: stamp.size, changed: stamp.changed, content: Some(version) }
}

pub(crate) fn failed() -> State {
    State::Failed { size: 1, changed: 1, reason: "ist verschlüsselt".to_owned(), trial: None }
}

impl Rack {
    pub(crate) fn new() -> Self {
        Self { shelf: Shelf::new(), manifest: Manifest::default(), whole: HashSet::new(), next: 1 }
    }

    const fn fresh(&mut self) -> u64 {
        self.next = self.next.saturating_add(1);
        self.next
    }

    fn catalog(&self) -> Result<Catalog, Failure> {
        Catalog::open(self.shelf.io(), Path::new(FOLDER), &self.manifest.catalogs, &Catalog::default())
    }

    pub(crate) fn holds(&self) -> Result<Holds, Failure> {
        Holds::open(self.shelf.io(), Path::new(FOLDER), &self.manifest, &Holds::default())
    }

    pub(crate) fn enter(&mut self, changes: &HoldChanges, rows: &[Entry]) -> Result<(), Failure> {
        let (catalog, holds, whole) = (self.catalog()?, self.holds()?, self.whole.clone());
        let before = HoldsBefore { io: self.shelf.io(), catalog: &catalog, holds: &holds };
        let step = changes.beside(&before, RowsEntering { rows, contents: &whole })?;
        if !step.is_empty() {
            let id = self.fresh();
            let Shelf { files, deadline, .. } = &self.shelf;
            let layer = put_holds(files, Path::new(FOLDER), id, *deadline, |writer| step.write(writer))?;
            step.record(Some(layer), &mut self.manifest);
        }
        let (id, layer) = (self.fresh(), encoded(rows)?);
        place(&self.shelf.files, Path::new(FOLDER), &catalog_name(id), &layer.bytes)?;
        self.manifest.catalogs.push(Layered { id, imprint: layer.imprint });
        Ok(())
    }

    pub(crate) fn write(&mut self, holds: &[NewHold]) -> Result<WrittenHolds, Failure> {
        let (id, Shelf { files, deadline, .. }) = (self.fresh(), &self.shelf);
        let sorted: BTreeMap<ContentHash, &NewHold> = holds.iter().map(|hold| (hold.document.content, hold)).collect();
        let write = |writer: &mut HoldLayerWriter<'_>| sorted.values().try_for_each(|hold| writer.hold(hold));
        let layer = put_holds(files, Path::new(FOLDER), id, *deadline, write)?;
        let pages = sorted.iter().map(|(content, hold)| (*content, wide(hold.pages.listed.len()))).collect();
        Ok(WrittenHolds { layer, pages })
    }

    pub(crate) fn hold(&mut self, held: &[(u64, u64)], documents: &[NewHold]) -> Result<(), Failure> {
        self.enter_with(held, documents, &[])
    }

    pub(crate) fn enter_with(
        &mut self,
        held: &[(u64, u64)],
        documents: &[NewHold],
        rows: &[Entry],
    ) -> Result<(), Failure> {
        let mut changes = paths_held(held);
        if !documents.is_empty() {
            changes.adopt(self.write(documents)?);
        }
        self.enter(&changes, rows)
    }

    pub(crate) fn fold(&mut self, from: usize) -> Result<Layered, Failure> {
        let (id, holds, io) = (self.fresh(), self.holds()?, self.shelf.io());
        let mut standing = 0;
        let write = |writer: &mut HoldLayerWriter<'_>| {
            holds.fold(io, from, writer)?;
            standing = writer.holding();
            Ok(())
        };
        let layer = put_holds(&self.shelf.files, Path::new(FOLDER), id, self.shelf.deadline, write)?;
        folded_over(&mut self.manifest.holds, from, Some(HeldLayer { layer, standing }));
        Ok(layer)
    }

    pub(crate) fn rows(&self) -> Result<HeldRows, Failure> {
        held_rows(&self.shelf, &self.holds()?)
    }
}

pub(crate) fn held_rows(shelf: &Shelf, holds: &Holds) -> Result<HeldRows, Failure> {
    let (io, mut rows) = (shelf.io(), HeldRows::default());
    holds.paths(io, &mut |held| {
        assert_eq!(holds.get(io, &held.path)?.as_ref(), Some(&held));
        let described = holds.document(io, &held.content)?.zip(holds.pages(io, &held.content)?);
        let whole = described.zip(holds.converted(io, &held.content, unopened)?);
        let hold = |((document, pages), converted)| (held.content, NewHold { document, pages, converted });
        rows.documents.extend(whole.map(hold));
        rows.paths.insert(held.path.clone(), held);
        Ok(true)
    })?;
    Ok(rows)
}

pub(crate) fn drawn_holds(seeded: &mut Seeded, layers: Vec<Layered>) -> Vec<HeldLayer> {
    layers.into_iter().map(|layer| HeldLayer { layer, standing: seeded.draw() }).collect()
}

pub(crate) fn hold_in_one(rack: &mut Rack, held: &[(u64, u64)], documents: &[NewHold]) -> Result<(), Failure> {
    let from = rack.manifest.holds.len();
    rack.hold(held, documents)?;
    rack.fold(from).map(drop)
}

pub(crate) fn draw(rack: &mut Rack, held: &NewHold) -> Result<(), Failure> {
    let mut changes = HoldChanges::default();
    if let Some(drawn) = pages_drawn(held) {
        changes.draw(drawn);
    }
    rack.enter(&changes, &[])
}
