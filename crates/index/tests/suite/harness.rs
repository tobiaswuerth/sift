use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_index::collection::Collection;
use sift_index::entering::{self, AfterEntry, Entering, PagesEntering, ReadingsMade, write_holds};
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::failure::Failure;
use sift_store::hold_changes::HoldChanges;
use sift_store::holds::NewHold;
use sift_store::manifest::Manifest;
use sift_store::pages::readings_of;
use sift_store::readings::{PictureReading, ReadingStep};
use sift_store::records::{PageOutcome, PageRecord, PagedDocument};
use sift_testkit::held::{HELD_AT, held_path, hold, pages_drawn, to_draw};
use sift_testkit::pages::{asked, page_read, read_step};

use crate::rig::{Rig, segment};

pub(crate) type Pictures = BTreeMap<String, Vec<u64>>;

#[derive(Clone, Debug)]
pub(crate) enum Event {
    Hold { path: String, text: String, pictures: Vec<u64> },
    Draw(String),
    Read(BTreeSet<u64>),
    HandOver(String),
    Lose(String),
    Repeat(String),
    Fold,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Seen {
    pub(crate) held: BTreeMap<String, String>,
    pub(crate) entered: BTreeMap<String, String>,
    pub(crate) pictures: Pictures,
}

pub(crate) fn picture(number: u64) -> ContentHash {
    ContentHash::of(format!("picture {number}").as_bytes())
}

pub(crate) fn content(text: &str) -> ContentHash {
    ContentHash::of(text.as_bytes())
}

pub(crate) fn row(path: &str, state: State) -> Entry {
    Entry { path: path.to_owned(), state }
}

pub(crate) fn entered(stamp: Stamp, text: &str) -> State {
    State::Entered { size: stamp.size, changed: stamp.changed, content: Some(content(text)) }
}

pub(crate) fn made(readings: &[PictureReading], pictures: &BTreeSet<ContentHash>) -> Vec<PictureReading> {
    readings.iter().filter(|reading| pictures.contains(&reading.key.asked.picture)).cloned().collect()
}

struct Publishing<'a> {
    collection: &'a Collection,
    before: Arc<Snapshot>,
    manifest: Manifest,
    whole: HashSet<ContentHash>,
}

impl Publishing<'_> {
    fn into_manifest(self) -> Manifest {
        self.manifest
    }

    fn arrive(&mut self, rows: &[Entry], holds: &HoldChanges) -> Result<AfterEntry, Failure> {
        let entering = Entering { rows, contents: &self.whole, holds };
        entering::enter(self.collection, &self.before, &entering, &mut self.manifest)
    }

    fn read(&mut self, pictures: &BTreeSet<u64>) -> Result<(), Failure> {
        let mut readings: Vec<_> = pictures
            .iter()
            .map(|number| read_step(asked(picture(*number)), ReadingStep::Outline, &number.to_le_bytes()))
            .collect();
        readings.sort_by_key(|reading| reading.key);
        let after = self.arrive(&[], &HoldChanges::default())?;
        let wanted = readings.iter().map(|reading| reading.key.asked.picture).collect();
        let of = |asked: &BTreeSet<ContentHash>| made(&readings, asked);
        let made_now = ReadingsMade { pictures: &wanted, of: &of };
        let entering = PagesEntering { documents: &[], records: &[], readings: made_now };
        after.enter_pages(self.collection, &entering, &mut self.manifest)?;
        Ok(())
    }

    fn enter(&mut self, seen: &Seen, text: &str) -> Result<(), Failure> {
        let rows: Vec<Entry> = seen
            .held
            .iter()
            .filter(|(_, held)| held.as_str() == text)
            .map(|(path, _)| row(path, entered(HELD_AT, text)))
            .collect();
        self.manifest.segments.push(segment(self.collection, &[text])?);
        self.whole.insert(content(text));
        let after = self.arrive(&rows, &HoldChanges::default())?;
        let shown = seen.pictures.get(text).cloned().unwrap_or_default();
        let document = PagedDocument { content: content(text), pages: 1, ..PagedDocument::default() };
        let records: Vec<PageRecord> = (1..)
            .zip(&shown)
            .map(|(page, number)| {
                let outcome = PageOutcome::Read { picture: picture(*number), end: PageEnd::Whole };
                PageRecord { outcome, ..page_read(content(text), page, PageEnd::Whole) }
            })
            .collect();
        let readings = ReadingsMade { pictures: &BTreeSet::new(), of: &|_| Vec::new() };
        let entering = PagesEntering { documents: &[document], records: &records, readings };
        after.enter_pages(self.collection, &entering, &mut self.manifest)?;
        Ok(())
    }

    fn fold(&mut self) -> Result<(), Failure> {
        let after = self.arrive(&[], &HoldChanges::default())?;
        let io = self.collection.working();
        let carried = &mut |document: &ContentHash| Ok(!after.catalog().holders(io, document, 1)?.is_empty());
        after.fold_pages(self.collection, &mut self.manifest, carried)?;
        after.fold(self.collection, &mut self.manifest, &mut |_| Ok(true))
    }
}

fn described(text: &str, pictures: &[u64]) -> NewHold {
    let shown: Vec<ContentHash> = pictures.iter().map(|number| picture(*number)).collect();
    hold(content(text), &shown)
}

pub(crate) fn undrawn(seen: &Seen, event: &Event) -> Option<String> {
    let Event::Hold { text, .. } = event else { return None };
    (!seen.held.values().any(|held| held == text)).then(|| text.clone())
}

pub(crate) fn carried_out(collection: &Collection, seen: &Seen, event: &Event) -> Result<(), Failure> {
    carried_out_with(collection, seen, event, to_draw)
}

fn carried_out_with(
    collection: &Collection,
    seen: &Seen,
    event: &Event,
    first: impl Fn(NewHold) -> NewHold,
) -> Result<(), Failure> {
    let turn = collection.turn();
    let before = turn.snapshot();
    let mut publishing = Publishing { collection, manifest: before.manifest().clone(), before, whole: HashSet::new() };
    match event {
        Event::Hold { path, text, pictures } => {
            let mut changes = HoldChanges::default();
            changes.hold_path(held_path(path, content(text)));
            if !seen.held.values().any(|held| held == text) {
                let new = BTreeMap::from([(content(text), first(described(text, pictures)))]);
                changes.adopt(write_holds(collection, &new)?.ok_or_else(|| Failure::Missing(text.into()))?);
            }
            publishing.arrive(&[], &changes)?;
        }
        Event::Draw(text) => {
            let mut changes = HoldChanges::default();
            let shown = seen.pictures.get(text).cloned().unwrap_or_default();
            changes.draw(pages_drawn(&described(text, &shown)).ok_or_else(|| Failure::Missing(text.into()))?);
            publishing.arrive(&[], &changes)?;
        }
        Event::Read(pictures) => publishing.read(pictures)?,
        Event::HandOver(text) => publishing.enter(seen, text)?,
        Event::Lose(path) => drop(publishing.arrive(&[row(path, State::Gone)], &HoldChanges::default())?),
        Event::Repeat(path) => {
            let rows = seen.entered.get(path).map(|text| row(path, entered(Stamp::UNSETTLED, text)));
            publishing.arrive(rows.as_slice(), &HoldChanges::default())?;
        }
        Event::Fold => publishing.fold()?,
    }
    turn.publish(publishing.into_manifest())?;
    collection.files().sweep()
}

pub(crate) fn done(collection: &Collection, seen: &mut Seen, event: &Event) -> Result<(), Failure> {
    carried_out_with(collection, seen, event, std::convert::identity)?;
    *seen = seen.clone().after(event);
    Ok(())
}

impl Seen {
    pub(crate) fn after(mut self, event: &Event) -> Self {
        match event {
            Event::Hold { path, text, pictures } => {
                self.held.insert(path.clone(), text.clone());
                self.pictures.entry(text.clone()).or_insert_with(|| pictures.clone());
            }
            Event::HandOver(text) => {
                for (path, entering) in self.held.extract_if(.., |_, held| held == text) {
                    self.entered.insert(path, entering);
                }
            }
            Event::Lose(path) => {
                self.held.remove(path);
                self.entered.remove(path);
            }
            Event::Draw(_) | Event::Read(_) | Event::Repeat(_) | Event::Fold => {}
        }
        let known: BTreeSet<&String> = self.held.values().chain(self.entered.values()).collect();
        self.pictures.retain(|text, _| known.contains(text));
        self
    }
}

pub(crate) fn is_read(rig: &Rig, collection: &Collection, number: u64) -> Result<bool, Failure> {
    let readings = readings_of(collection.snapshot().pages(), rig.io(), &asked(picture(number)))?;
    Ok(readings.iter().any(|reading| reading.packed == number.to_le_bytes()))
}

pub(crate) fn held_texts(rig: &Rig, collection: &Collection) -> Result<BTreeMap<String, ContentHash>, Failure> {
    let (snapshot, mut held) = (collection.snapshot(), BTreeMap::new());
    snapshot.holds().paths(rig.io(), &mut |found| {
        held.insert(found.path, found.content);
        Ok(true)
    })?;
    Ok(held)
}
