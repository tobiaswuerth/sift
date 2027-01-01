use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::page::PageToRead;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_index::frames::{MOST_FRAME, sealed, unsealed};
use sift_index::segment::Derived;
use sift_index::snapshot::Snapshot;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout, read_readouts, write_readouts};
use sift_store::catalog::Entry;
use sift_store::failure::Failure;
use sift_store::holds::{DrawnBy, HeldDocument, HeldPages, HeldPath, NewHold, holders, pages_held};
use sift_store::records::ReadBy;
use sift_store::spool::peak;

use crate::claims::Mishap;
use crate::disk_ledger::SpaceGranted;
use crate::drafting::{PagedParts, Parts, PartsLaid, plain_draft, woven_draft};
use crate::fold::needed;
use crate::hold_batch::{PackedHold, WrittenBatch};
use crate::hold_queue::ReadAgain;
use crate::page_reading::PageReading;
use crate::page_texts::{PageTexts, ReadingsKnown, pages_lacking, pages_left};
use crate::run::{Run, checked, drawing, path_held};
use crate::work::WholeDocument;

const MOST_CONVERTED: u64 = MOST_FRAME;
const TEXT_TOO_LONG: &str = "holds more text than sift keeps while its pages are read: split the file";
const PAGE_BYTES: u64 = 64;

struct Unwoven {
    blocks: Vec<Piece>,
    fields: Vec<FieldValue>,
}

fn packed(blocks: Vec<Piece>, fields: Vec<FieldValue>) -> Result<Option<Vec<u8>>, Failure> {
    let mut writer = Writer::default();
    write_readouts(&mut writer, &[Readout { fields, ..Readout::of(blocks) }]);
    let raw = writer.finish();
    if wide(raw.len()) > MOST_CONVERTED { Ok(None) } else { sealed(&raw).map(Some) }
}

fn unpacked(packed: &[u8]) -> Result<Unwoven, Damaged> {
    let raw = unsealed(packed, MOST_CONVERTED)?;
    match read_readouts(&mut Reader::new(&raw))?.pop() {
        Some(Readout { body: Body::Blocks(blocks), fields, .. }) => Ok(Unwoven { blocks, fields }),
        _ => Err(Damaged),
    }
}

pub(crate) fn readings_known(run: &Run, content: ContentHash) -> Result<ReadingsKnown<'_>, Failure> {
    ReadingsKnown::of(&run.collection, &run.unpublished_readings, content, drawing(run))
}

fn counted(run: &Run, reading: &PageReading, content: ContentHash) -> Result<Option<u64>, Failure> {
    let (snapshot, io) = (run.collection.snapshot(), run.collection.working());
    let Some(held) = snapshot.holds().pages(io, &content)? else { return Ok(None) };
    let now = reading.plan.identity().map(|_known| reading.by());
    pages_left(&readings_known(run, content)?, held, now).map(Some)
}

pub(crate) fn count_pages(run: &Run, reading: &PageReading, most: usize) -> Result<bool, Failure> {
    reading.holds.count_each(most, |content| counted(run, reading, content))
}

pub(crate) fn note_hold(run: &Run, reading: &PageReading, content: ContentHash) {
    let pages = pages_held(run.collection.working(), run.collection.snapshot().holds(), &content);
    let pages = checked(run, pages, None).unwrap_or_default();
    reading.holds.of(content).note(pages);
}

pub(crate) fn note_other_holds(run: &Run) {
    let Some(reading) = &run.reading else { return };
    for held in run.held_paths.unserved().iter().filter_map(|path| path_held(run, path)) {
        note_hold(run, reading, held.content);
    }
}

pub(crate) fn queue_hold(run: &Run, reading: &PageReading, held: &HeldPath) {
    if run.held_paths.note_held(held) {
        note_hold(run, reading, held.content);
        reading.holds.of(held.content).queue();
        reading.first.come();
    }
}

pub(crate) fn draft(run: &Run, entry: &Entry, laid: PartsLaid) -> Option<Derived> {
    match laid {
        PartsLaid::Text { converted, parts } => Some(plain_draft(run, converted, parts)),
        PartsLaid::Blocks(PagedParts { parts, to_read }) => blocks_draft(run, entry, parts, to_read),
    }
}

pub(crate) fn blocks_draft(run: &Run, entry: &Entry, parts: Parts, to_read: Vec<PageToRead>) -> Option<Derived> {
    if to_read.is_empty() {
        return Some(woven_draft(run, &entry.path, parts, PageTexts::default()));
    }
    if let (Some(reading), Some(converter)) = (&run.reading, parts.convert.clone()) {
        let holding =
            DocumentToHold { run, reading, entry, document: HeldDocument { content: parts.content, converter } };
        return checked(run, holding.draft(parts, to_read), None);
    }
    let texts = checked(run, texts_without_a_model(run, parts.content, &to_read), PageTexts::default());
    Some(woven_draft(run, &entry.path, parts, texts))
}

struct DocumentToHold<'a> {
    run: &'a Run,
    reading: &'a PageReading,
    entry: &'a Entry,
    document: HeldDocument,
}

impl DocumentToHold<'_> {
    fn draft(self, parts: Parts, to_read: Vec<PageToRead>) -> Result<Option<Derived>, Failure> {
        let (run, by) = (self.run, self.reading.by());
        let known = readings_known(run, self.document.content)?;
        let pages = match known.drawn_before(&to_read, by) {
            Some(listed) if pages_lacking(&known, &listed, by)? == 0 => {
                let texts = known.read(&listed, by)?;
                if texts.lacking == 0 {
                    return Ok(Some(woven_draft(run, &self.entry.path, parts, texts)));
                }
                run.unpublished_readings.distrust(&texts.unread);
                HeldPages { drawn: Some(drawn_by(run, by)), listed }
            }
            Some(listed) => HeldPages { drawn: Some(drawn_by(run, by)), listed },
            None => HeldPages::to_draw(to_read),
        };
        self.hold(parts, pages).map(|()| None)
    }

    fn hold(self, parts: Parts, pages: HeldPages) -> Result<(), Failure> {
        if self.held_already()? {
            return Ok(());
        }
        let Self { run, reading, entry, document } = self;
        let content = document.content;
        let Some(packet) = packed(parts.blocks, parts.fields)? else {
            run.claims.fail(&content, Mishap { reason: TEXT_TOO_LONG.to_owned(), trial: None, passing: false });
            return Ok(());
        };
        let count = wide(pages.listed.len());
        let bytes = wide(packet.len()).saturating_add(PAGE_BYTES.saturating_mul(count));
        let promise = match granted(run, peak(bytes))? {
            SpaceGranted::Room(promise) => promise,
            SpaceGranted::Short(short) => {
                run.claims.lack_room(&content, short);
                return Ok(());
            }
        };
        let hold = NewHold { document, pages, converted: packet };
        let ready = PackedHold { hold, entry: entry.clone(), bytes, promise };
        let written = reading.holds.of(content).note_before(count, || run.hold_batch.add(&run.collection, ready))?;
        for batch in written {
            take_batch(run, batch);
        }
        reading.first.come();
        Ok(())
    }

    fn held_already(&self) -> Result<bool, Failure> {
        let Self { run, reading, entry, document } = self;
        let (io, content) = (run.collection.working(), document.content);
        let held = |snapshot: &Snapshot| {
            let known = snapshot.holds().document(io, &content)?;
            Ok::<_, Failure>(known.as_ref() == Some(document))
        };
        if !held(&run.collection.snapshot())? {
            return Ok(false);
        }
        let turn = run.collection.turn();
        let snapshot = turn.snapshot();
        let still = held(&snapshot)?;
        if still {
            let pages = pages_held(io, snapshot.holds(), &content)?.unwrap_or_default();
            reading.holds.of(content).note_before(pages, || {
                locked(&run.done).entries.note_older((*entry).clone());
                Ok(())
            })?;
            reading.first.come();
        }
        drop(turn);
        Ok(still)
    }
}

pub(crate) fn drawn_by(run: &Run, by: ReadBy) -> DrawnBy {
    DrawnBy { drawing: drawing(run), by }
}

fn take_batch(run: &Run, batch: WrittenBatch) {
    let mut done = locked(&run.done);
    batch.entries.into_iter().for_each(|entry| done.entries.note_older(entry));
    done.holds.push(batch.holds);
}

pub(crate) fn write_batch(run: &Run) -> Result<(), Failure> {
    run.hold_batch.write(&run.collection)?.into_iter().for_each(|batch| take_batch(run, batch));
    Ok(())
}

pub(crate) fn granted(run: &Run, bytes: u64) -> Result<SpaceGranted, Failure> {
    let folding = locked(&run.folding);
    run.ledger.grant(bytes, || {
        let free = run.collection.working().files.free(run.collection.folder())?;
        Ok(free.saturating_sub(needed(&run.collection.snapshot(), &folding)))
    })
}

pub(crate) fn whole_draft(run: &Run, whole: &WholeDocument) -> Option<Derived> {
    let reading = run.reading.as_ref()?;
    let content = whole.content;
    let parts = checked(run, parts_held(run, content), None)?;
    let texts = readings_known(run, content).and_then(|known| known.read(&whole.listed, reading.by()));
    let texts = checked(run, texts.map(Some), None)?;
    if texts.lacking > 0 {
        reading.lose_readings(content, &whole.address);
        let first = run.unpublished_readings.distrust(&texts.unread);
        let again = if first { ReadAgain::InThisSync } else { ReadAgain::InTheNext };
        reading.holds.of(content).take_back(texts.lacking, again);
        return None;
    }
    let draft = woven_draft(run, &whole.address, parts, texts);
    if checked(run, held_earlier(run, &content), false) {
        let mut changes = locked(&run.changes);
        changes.late.passages = changes.late.passages.saturating_add(wide(draft.cuts.len()));
    }
    Some(draft)
}

fn held_earlier(run: &Run, content: &ContentHash) -> Result<bool, Failure> {
    let held = holders(run.collection.working(), run.collection.snapshot().holds(), content)?;
    Ok(held.iter().any(|held| run.held_paths.held_earlier(&held.path, content)))
}

fn parts_held(run: &Run, content: ContentHash) -> Result<Option<Parts>, Failure> {
    let (snapshot, io) = (run.collection.snapshot(), run.collection.working());
    let Some(HeldDocument { converter, .. }) = snapshot.holds().document(io, &content)? else { return Ok(None) };
    let unwoven = snapshot.holds().converted(io, &content, unpacked)?;
    Ok(unwoven.map(|Unwoven { blocks, fields }| Parts { content, convert: Some(converter), blocks, fields }))
}

fn texts_without_a_model(run: &Run, content: ContentHash, to_read: &[PageToRead]) -> Result<PageTexts, Failure> {
    let (snapshot, known) = (run.collection.snapshot(), readings_known(run, content)?);
    let held = snapshot.holds().pages(run.collection.working(), &content)?;
    let same = |pages: &HeldPages| pages.listed.iter().map(|listed| &listed.page).eq(to_read);
    let of_whatever_size = |by: DrawnBy| by.drawing == drawing(run);
    let drawn = held.filter(same).filter(|pages| pages.drawn.is_some_and(of_whatever_size));
    let listed = drawn.unwrap_or_else(|| HeldPages::to_draw(to_read.to_vec()));
    let nobody = ReadBy { readers: ContentHash::default(), longest: 0 };
    known.read(&listed.listed, listed.drawn.map_or(nobody, |drawing| drawing.by))
}
