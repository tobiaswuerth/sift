use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sift_core::fields::{FieldValue, PAGES, PAGES_UNREAD, PAGES_WITHOUT_TEXT};
use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageEnd, PageToRead, ReadingCause};
use sift_core::wire::Writer;
use sift_index::frames::squeezed;
use sift_proto::readout::Readout;
use sift_store::catalog::Entry;
use sift_store::files::Files;
use sift_store::manifest::{Manifest, pages_name};
use sift_store::records::{PageSpan, PagedDocument};
use sift_store::totals::{PageSum, PageTotals};
use sift_testkit::converter::{ConverterFake, nest};
use sift_testkit::kit::Kit;
use sift_testkit::pages::{PageRows, page_read, put_pages};

use crate::nested::{Tested, field, inner, outer, rig};
use crate::refused::reopened;
use crate::support::{put, sized};

const CAUSE: &str = "is damaged";
const SCANNED: &str = "---\npages: 3\npages_without_text: 3\n---\n\nA stamp.\n";

pub(crate) fn scan(readout: Readout, pages: u32, waiting: &[u32]) -> Readout {
    let without = field(PAGES_WITHOUT_TEXT, &waiting.len().to_string());
    let to_read = waiting.iter().map(|number| PageToRead::whole(*number, ReadingCause::Wordless));
    let source = Some(ContentHash::of(format!("{pages} {waiting:?}").as_bytes()));
    Readout { fields: vec![field(PAGES, &pages.to_string()), without], to_read: to_read.collect(), source, ..readout }
}

fn entries(kit: &Kit) -> Tested<Vec<Entry>> {
    let mut held = Vec::new();
    kit.collection.snapshot().catalog().scan(kit.collection.working(), "", &mut |entry| {
        held.push(entry);
        true
    })?;
    Ok(held)
}

fn told(kit: &Kit, content: &ContentHash) -> Tested<Vec<FieldValue>> {
    let (snapshot, io) = (kit.collection.snapshot(), kit.collection.working());
    let seat = snapshot.place(io, content)?.ok_or("the content lies in no segment")?;
    let part = snapshot.parts().get(usize::try_from(seat.part)?).ok_or("the segment is missing")?;
    let held = part.opened.texts.content(io, seat.content)?.ok_or("the content is missing")?;
    Ok(part.opened.texts.fields(io, &held)?)
}

pub(crate) fn paged(kit: &Kit) -> Tested<BTreeMap<String, PagedDocument>> {
    let (snapshot, io) = (kit.collection.snapshot(), kit.collection.working());
    let mut rows = BTreeMap::new();
    for Entry { path, state } in entries(kit)? {
        if let Some(content) = state.content()
            && let Some(document) = snapshot.pages().document(io, content)?
        {
            rows.insert(path, document);
        }
    }
    Ok(rows)
}

pub(crate) fn assert_pages_add_up(kit: &Kit, drawn: &str) -> Tested {
    let rows = paged(kit)?;
    let mut counted = Vec::new();
    for Entry { path, state } in entries(kit)? {
        let Some(content) = state.content() else { continue };
        let names = [PAGES, PAGES_WITHOUT_TEXT, PAGES_UNREAD];
        if told(kit, content)?.iter().any(|field| names.contains(&field.name.as_str())) {
            counted.push(path);
        }
    }
    assert_eq!(rows.keys().cloned().collect::<Vec<String>>(), counted, "{drawn}");
    let sum = rows.values().fold(PageTotals::default(), |sum, row| sum.plus(row.totals(), 1));
    assert_eq!(kit.collection.snapshot().manifest().totals, sum, "{drawn}");
    Ok(())
}

fn report(fake: &ConverterFake, kit: &Kit) {
    nest(
        fake,
        "report.aa",
        vec![scan(outer("granite cover"), 6, &[2, 3, 5]), scan(inner("one.md", "basalt"), 4, &[1])],
    );
    kit.tree.put("report.aa", "the bytes of the report");
    kit.tree.put("note.md", "---\npages: 7\npages_unread: 2\nunread_cause: is damaged\n---\n\nmarl note\n");
    kit.tree.put("plain.md", "a note without pages");
}

const REPORT: PageTotals = PageTotals {
    textless: PageSum { documents: 2, pages: 4 },
    unread: PageSum { documents: 1, pages: 2 },
    waiting: PageSum { documents: 2, pages: 4 },
    read: 0,
    cut: 0,
    refused: 0,
    to_place: PageSum { documents: 0, pages: 0 },
    left_out: PageSum { documents: 0, pages: 0 },
};

const fn span(first: u32, last: u32) -> PageSpan {
    PageSpan { first, last, cause: ReadingCause::Wordless }
}

pub(crate) fn row(kit: &Kit, path: &str) -> Tested<PagedDocument> {
    Ok(paged(kit)?.remove(path).ok_or("a row of pages")?)
}

pub(crate) fn packed(text: &str) -> Tested<Vec<u8>> {
    let mut writer = Writer::default();
    writer.number(wide(text.len()));
    writer.raw(&squeezed(text.as_bytes())?);
    Ok(writer.finish())
}

pub(crate) fn add_layer(kit: &Kit, rows: &PageRows) -> Tested {
    let (io, id) = (kit.collection.working(), kit.collection.fresh());
    let layer = put_pages(kit.files.as_ref(), kit.collection.folder(), id, rows, io.deadline)?;
    let now = kit.collection.snapshot().manifest().clone();
    let layers = now.pages.iter().copied().chain([layer]).collect();
    kit.collection.turn().publish(Manifest { pages: layers, ..now })?;
    Ok(())
}

fn read_on(kit: &Kit, path: &str, pages: &[(u32, PageEnd)]) -> Tested {
    let (document, mut rows) = (row(kit, path)?, PageRows::default());
    for (page, end) in pages {
        rows.keep(page_read(document.content, *page, *end), &packed("the text that was read")?);
    }
    add_layer(kit, &rows)
}

fn stranger(number: u8) -> PageRows {
    let mut rows = PageRows::default();
    rows.note(PagedDocument { content: ContentHash::of(&[number]), pages: 1, ..PagedDocument::default() });
    rows
}

#[test]
fn a_sync_notes_the_pages_that_wait_to_be_read_and_the_state_counts_them() -> Tested {
    let (fake, kit) = rig()?;
    report(&fake, &kit);
    assert_eq!(kit.sync()?.failures, 0);
    let cover = row(&kit, "report.aa")?;
    assert_eq!((cover.pages, cover.without, cover.waiting), (6, 3, vec![span(2, 3), span(5, 5)]));
    assert_eq!(row(&kit, "report.aa#one.md")?.waiting, [span(1, 1)]);
    let note = row(&kit, "note.md")?;
    assert_eq!((note.pages, note.unread, note.cause.as_str(), note.waiting.len()), (7, 2, CAUSE, 0));
    assert_eq!(kit.collection.snapshot().manifest().totals, REPORT);
    assert_pages_add_up(&kit, "")
}

fn counts(rows: &BTreeMap<String, PagedDocument>) -> Vec<(&str, [u64; 3])> {
    rows.iter().map(|(path, row)| (path.as_str(), [row.pages, row.without, row.unread])).collect()
}

#[test]
fn any_one_of_the_three_counts_gives_a_converted_document_its_row() -> Tested {
    let (fake, kit) = rig()?;
    for name in [PAGES, PAGES_WITHOUT_TEXT, PAGES_UNREAD] {
        let file = format!("{name}.aa");
        nest(&fake, &file, vec![Readout { fields: vec![field(name, "1")], ..outer(name) }]);
        kit.tree.put(&file, name);
    }
    nest(&fake, "none.aa", vec![Readout { fields: vec![field(PAGES, "0")], ..outer("none") }]);
    kit.tree.put("none.aa", "none");
    kit.sync()?;
    let expected = [("pages.aa", [1, 0, 0]), ("pages_unread.aa", [0, 0, 1]), ("pages_without_text.aa", [0, 1, 0])];
    assert_eq!(counts(&paged(&kit)?), expected);
    Ok(())
}

#[test]
fn a_note_has_a_row_for_the_pages_it_lacks_and_none_for_the_pages_of_the_book_it_tells_of() -> Tested {
    let (fake, kit) = rig()?;
    report(&fake, &kit);
    kit.tree.put("book.md", "---\npages: 320\n---\n\nA book of chalk.\n");
    kit.tree.put("books.jsonl", "{\"id\": \"slate\", \"text\": \"A book of slate.\", \"pages\": 210}\n");
    kit.tree.put("lacking.md", "---\npages_without_text: 2\n---\n\nA stamp.\n");
    kit.sync()?;
    let rows = paged(&kit)?;
    assert_eq!(rows.keys().collect::<Vec<&String>>(), ["lacking.md", "note.md", "report.aa", "report.aa#one.md"]);
    let layer = kit.collection.snapshot().manifest().pages.first().copied().ok_or("a layer")?;
    kit.files.remove(&kit.collection.folder().join(pages_name(layer.id)))?;
    let healed = reopened(&kit, &kit.files)?;
    assert_eq!(healed.sync()?.passages, 4);
    assert_eq!(paged(&healed)?, rows);
    Ok(())
}

#[test]
fn a_document_inside_another_takes_up_what_a_newer_converter_says_of_its_waiting_pages_alone() -> Tested {
    let (fake, kit) = rig()?;
    let within = |waiting: &[u32]| Readout {
        to_read: scan(inner("one.md", "basalt"), 4, waiting).to_read,
        ..scan(inner("one.md", "basalt"), 4, &[1])
    };
    nest(&fake, "pack.aa", vec![outer("granite cover"), within(&[1])]);
    kit.tree.put("pack.aa", "the bytes of the pack");
    kit.sync()?;
    assert_eq!(row(&kit, "pack.aa#one.md")?.waiting, [span(1, 1)]);
    nest(&fake, "pack.aa", vec![outer("granite cover"), within(&[1, 3])]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    kit.sync()?;
    assert_eq!(row(&kit, "pack.aa#one.md")?.waiting, [span(1, 1), span(3, 3)]);
    assert_eq!(kit.collection.snapshot().manifest().totals.waiting, PageSum { documents: 1, pages: 2 });
    Ok(())
}

#[test]
fn a_document_and_its_waiting_pages_come_in_one_state_or_not_at_all() -> Tested {
    let (fake, kit) = rig()?;
    report(&fake, &kit);
    for crash in 0.. {
        let files = Arc::new(kit.files.faults.restarted());
        files.faults.crash_at(files.faults.changes().saturating_add(crash));
        let whole = reopened(&kit, &files)?.synced(Duration::ZERO).is_ok();
        let opened = reopened(&kit, &Arc::new(files.faults.restarted()))?;
        assert_pages_add_up(&opened, &format!("crash {crash}"))?;
        opened.sync()?;
        assert_eq!(opened.collection.snapshot().manifest().totals, REPORT, "crash {crash}");
        assert_pages_add_up(&opened, &format!("after crash {crash}"))?;
        if whole {
            assert!(crash > 20, "{crash}");
            return Ok(());
        }
    }
    Ok(())
}

#[test]
fn files_of_equal_bytes_each_count_their_pages_and_a_file_that_goes_takes_only_its_own() -> Tested {
    let (_, kit) = rig()?;
    kit.tree.put("one.md", SCANNED);
    kit.tree.put("two.md", SCANNED);
    let sum = |documents: u64| PageTotals {
        textless: PageSum { documents, pages: documents.saturating_mul(3) },
        ..PageTotals::default()
    };
    kit.sync()?;
    assert_eq!(kit.collection.snapshot().manifest().totals, sum(2));
    kit.tree.remove("one.md");
    kit.sync()?;
    assert_eq!(kit.collection.snapshot().manifest().totals, sum(1));
    kit.tree.put("two.md", "a note without pages");
    kit.sync()?;
    assert_eq!(kit.collection.snapshot().manifest().totals, sum(0));
    Ok(())
}

#[test]
fn a_page_that_was_read_stays_read_when_its_document_is_noted_again_and_waits_anew_in_other_bytes() -> Tested {
    let (fake, kit) = rig()?;
    report(&fake, &kit);
    kit.sync()?;
    read_on(&kit, "report.aa", &[(2, PageEnd::Whole), (5, PageEnd::AtBound)])?;
    let again = crate::recounted::aged(&kit)?;
    again.sync()?;
    let cover = row(&again, "report.aa")?;
    assert_eq!((cover.read, cover.cut, cover.waiting), (1, 1, vec![span(3, 3)]));
    assert_pages_add_up(&again, "read")?;
    again.tree.put("report.aa", "other bytes of the report");
    again.sync()?;
    let other = row(&again, "report.aa")?;
    assert_eq!((other.read, other.cut, other.waiting), (0, 0, vec![span(2, 3), span(5, 5)]));
    assert_pages_add_up(&again, "changed")
}

#[test]
fn a_document_that_returns_while_its_text_lies_in_a_segment_has_its_pages_though_layers_were_folded() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 40);
    kit.tree.put("scan.md", SCANNED);
    sized(&kit, 64)?;
    let before = row(&kit, "scan.md")?;
    let seat = kit.collection.snapshot().place(kit.collection.working(), &before.content)?.ok_or("a text")?;
    kit.tree.remove("scan.md");
    sized(&kit, 64)?;
    for number in 0..3 {
        add_layer(&kit, &stranger(number))?;
    }
    kit.tree.put("plain.md", "a note without pages");
    sized(&kit, 64)?;
    let (snapshot, io) = (kit.collection.snapshot(), kit.collection.working());
    assert_eq!(snapshot.manifest().pages.len(), 1);
    assert_eq!(snapshot.place(io, &before.content)?, Some(seat));
    assert_eq!(snapshot.pages().document(io, &ContentHash::of(&[0]))?, None);
    assert_pages_add_up(&kit, "folded")?;
    kit.tree.put("scan.md", SCANNED);
    assert_eq!(sized(&kit, 64)?.passages, 0);
    assert_eq!(row(&kit, "scan.md")?, before);
    assert_pages_add_up(&kit, "returned")
}

#[test]
fn a_lost_layer_of_pages_is_made_again_by_the_next_sync_with_its_counts() -> Tested {
    let (fake, kit) = rig()?;
    report(&fake, &kit);
    kit.sync()?;
    let whole = kit.collection.snapshot().manifest().clone();
    let layer = whole.pages.first().ok_or("a layer")?;
    kit.files.remove(&kit.collection.folder().join(pages_name(layer.id)))?;
    let opened = reopened(&kit, &kit.files)?;
    let lost = opened.collection.snapshot().manifest().clone();
    assert_eq!((lost.lacking, lost.totals, lost.documents), (true, PageTotals::default(), whole.documents));
    let healed = opened.sync()?;
    assert_eq!((healed.added, healed.removed, healed.failures), (0, 0, 0));
    let now = opened.collection.snapshot().manifest().clone();
    assert_eq!((now.lacking, now.totals, now.documents), (false, REPORT, whole.documents));
    assert_pages_add_up(&opened, "healed")
}

#[test]
fn a_lost_layer_of_read_pages_has_only_the_document_stored_again_whose_pages_it_held() -> Tested {
    let (fake, kit) = rig()?;
    report(&fake, &kit);
    nest(&fake, "other.aa", vec![scan(outer("slate cover"), 3, &[1])]);
    nest(&fake, "titled.aa", vec![Readout { fields: vec![field("title", "Chalk")], ..outer("chalk cover") }]);
    kit.tree.put("other.aa", "the bytes of the other");
    kit.tree.put("titled.aa", "the bytes of the titled");
    kit.sync()?;
    read_on(&kit, "report.aa", &[(2, PageEnd::Whole), (3, PageEnd::Whole)])?;
    let read = kit.collection.snapshot().manifest().pages.last().copied().ok_or("a layer")?;
    let again = crate::recounted::aged(&kit)?;
    again.sync()?;
    assert_eq!((row(&again, "report.aa")?.read, row(&again, "other.aa")?.waiting), (2, vec![span(1, 1)]));
    kit.files.remove(&kit.collection.folder().join(pages_name(read.id)))?;
    let opened = reopened(&again, &kit.files)?;
    assert_eq!(opened.collection.snapshot().manifest().pages.len(), 2);
    assert_eq!(opened.sync()?.passages, 1);
    let cover = row(&opened, "report.aa")?;
    assert_eq!((cover.read, cover.waiting), (0, vec![span(2, 3), span(5, 5)]));
    assert_pages_add_up(&opened, "healed")
}

fn strangers(layer: u32) -> PageRows {
    let mut rows = PageRows::default();
    for number in 0..2_000_u32 {
        let content = ContentHash::of(&[layer.to_le_bytes(), number.to_le_bytes()].concat());
        rows.note(PagedDocument { content, pages: 1, ..PagedDocument::default() });
    }
    rows
}

fn reads_beside(layers: u32, marked: fn(Manifest) -> Manifest) -> Tested<(usize, u64)> {
    let kit = Kit::new()?;
    kit.tree.put("plain.md", "a note without pages");
    sized(&kit, 64)?;
    for layer in 0..layers {
        add_layer(&kit, &strangers(layer))?;
    }
    let now = kit.collection.snapshot().manifest().clone();
    kit.collection.turn().publish(marked(now))?;
    let files = Arc::new(kit.files.faults.restarted());
    let again = kit.again(&files)?;
    again.tree.put("new.md", "a note that came today");
    let before = files.faults.reads();
    sized(&again, 64)?;
    let left = again.collection.snapshot().manifest().pages.len();
    Ok((left, files.faults.reads().saturating_sub(before)))
}

#[test]
fn a_fold_and_a_new_count_of_page_layers_read_their_rows_64_kibibytes_ahead() -> Tested {
    let (whole, lacking) = (|now| now, |now| Manifest { lacking: true, ..now });
    let read = (reads_beside(3, whole)?, reads_beside(4, whole)?, reads_beside(3, lacking)?);
    assert_eq!(read, ((3, 28), (0, 40), (3, 42)));
    Ok(())
}
