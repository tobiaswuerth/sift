use std::thread::scope;

use sift_core::page::{DecoderTask, PageEnd};
use sift_core::wire::Writer;
use sift_index::frames::squeezed;
use sift_proto::calls::OutlinedRegion;
use sift_store::pages::readings_of;
use sift_store::readings::{PictureAsked, PictureReading, ReadingKey, ReadingOutcome, ReadingStep};
use sift_testkit::clock::until;
use sift_testkit::converter::nest;
use sift_testkit::drawer::DrawLot;
use sift_testkit::memory::bytes_read;
use sift_testkit::pages::{PageRows, page_read};
use sift_testkit::reader::{PageLot, page_name, whole};
use sift_testkit::seeded::Seeded;

use crate::nested::{Tested, inner, outer};
use crate::paged::{add_layer, row, scan};
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, describing_rig, ended, hash_shown, held, pages_of, picture_of, reading_rig,
    restarted, stored, texts, texts_of,
};
use crate::reading_space::letter;
use crate::unread_healing::give_up;

const WORDY: usize = 200 << 10;
const PAGES: u32 = 40;
const MOST_READING: usize = 64 << 20;
const MOST_FILES: usize = 33;

pub(crate) fn overlaid(rig: &ReadingRig, step: ReadingStep, packed: &[u8]) -> Tested {
    let picture = hash_shown(&picture_of("a.aa", 1)?);
    let key = ReadingKey { asked: PictureAsked { picture, readers: rig.model }, step };
    let mut rows = PageRows::default();
    let outcome = ReadingOutcome::Read { end: PageEnd::Whole };
    rows.read(PictureReading { key, outcome, packed: packed.to_vec() });
    add_layer(&rig.kit, &rows)
}

#[test]
fn a_stored_reading_that_cannot_be_unpacked_counts_as_none_and_the_picture_is_asked_again() -> Tested {
    let beyond = [0xff, 0xff, 0xff, 0xff, 0x7f];
    for step in [ReadingStep::Outline, ReadingStep::Region(0)] {
        for broken in [&b"\x05no frame"[..], &[], &[0x80], &beyond] {
            let rig = reading_rig(1)?;
            rig.scanned("a.aa", 1)?;
            rig.read()?;
            overlaid(&rig, step, broken)?;
            rig.scanned("b.aa", 1)?;
            rig.drawer.page("b.aa", 1, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
            let told = rig.read()?.reading.entered;
            assert_eq!((told, texts(&rig, "b.aa")?), (all(1), texts_of("a.aa", [1])), "{step:?} {broken:?}");
            assert_eq!(asked(&rig), pages_of("a.aa", [1, 1]), "{step:?} {broken:?}");
        }
    }
    Ok(())
}

#[test]
fn a_stored_reading_longer_than_64_mebibytes_counts_as_none() -> Tested {
    for (length, asked_again) in [(MOST_READING, 0), (MOST_READING + 1, 1)] {
        let rig = reading_rig(1)?;
        rig.scanned("a.aa", 1)?;
        rig.read()?;
        let mut packed = Writer::default();
        packed.number(u64::try_from(length)?);
        packed.raw(&squeezed(&vec![b' '; length])?);
        overlaid(&rig, ReadingStep::Region(0), &packed.finish())?;
        rig.scanned("b.aa", 1)?;
        rig.drawer.page("b.aa", 1, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
        assert_eq!(rig.read()?.reading.entered, all(1));
        assert_eq!(asked(&rig).len(), 1 + asked_again, "{length} bytes");
    }
    Ok(())
}

#[test]
fn a_picture_on_a_page_is_described_by_the_describing_model_and_kept_as_its_words() -> Tested {
    let rig = describing_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.lot("a.aa", 1, PageLot::Read(whole("![image](10,20,30,40) a drawing of a fern")))?;
    let corners = [0.0, 0.0, 4.0, 0.0, 4.0, 4.0, 0.0, 4.0];
    let owed = Some(DecoderTask::Picture);
    let region = OutlinedRegion { label: "image".to_owned(), corners, text: String::new(), owed };
    rig.line.fake().regions(&page_name("a.aa", 1), vec![region]);
    assert_eq!(rig.read()?.reading.entered, all(1));
    let asked = PictureAsked { picture: hash_shown(&picture_of("a.aa", 1)?), readers: rig.model };
    let kept = readings_of(rig.kit.collection.snapshot().pages(), rig.kit.collection.working(), &asked)?;
    let steps: Vec<ReadingStep> = kept.iter().map(|reading| reading.key.step).collect();
    assert_eq!(steps, [ReadingStep::Outline, ReadingStep::Picture(0)]);
    assert_eq!(texts(&rig, "a.aa")?, ["![a drawing of a fern]()"]);
    Ok(())
}

#[test]
fn a_long_reading_that_publishes_often_keeps_the_files_of_pages_few() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", PAGES)?;
    rig.holding("a.aa", &(1..=PAGES).collect::<Vec<u32>>())?;
    let (mut most, mut holds) = (0, 0);
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        for number in 1..=PAGES {
            let read = usize::try_from(number).unwrap_or(0);
            until(|| asked(&rig).len() == read || reading.is_finished());
            rig.line.let_go("a.aa", number);
            let kept = || stored(&rig, "a.aa", 1..=PAGES).is_ok_and(|kept| kept.len() == read);
            until(|| kept() || reading.is_finished());
            let snapshot = rig.kit.collection.snapshot();
            most = most.max(snapshot.manifest().pages.len());
            holds = holds.max(snapshot.manifest().holds.len());
        }
        ended(reading)
    })?;
    assert_eq!((report.reading.entered, texts(&rig, "a.aa")?), (all(u64::from(PAGES)), texts_of("a.aa", 1..=PAGES)));
    assert!(most.max(holds) <= MOST_FILES, "{most} and {holds} files for up to {} publishings", 2 * PAGES);
    Ok(())
}

#[test]
fn a_reading_is_kept_from_the_moment_its_document_is_held_and_never_before() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 9)?;
    rig.holding("a.aa", &[8])?;
    let first = std::sync::Arc::clone(&rig.line);
    rig.drawer.at_page("a.aa", 9, Box::new(move || drop(first.fake().asked(8))));
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        let kept = || stored(&rig, "a.aa", 1..=9).is_ok_and(|read| read.len() == 7);
        until(|| kept() || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    assert_eq!(report.reading.held, back(1, 2), "seven were read, and the eighth is at the model");
    assert_eq!((held(&rig)?, stored(&rig, "a.aa", 1..=9)?.len()), (vec!["a.aa".to_owned()], 7));
    Ok(())
}

#[test]
fn a_scan_whose_file_never_settles_is_read_once_and_stays_found() -> Tested {
    let rig = reading_rig(1)?;
    rig.kit.tree.put("pack.bb#one.md", "a file of that very name");
    nest(&rig.converter, "pack.bb", vec![scan(outer("a cover"), 1, &[1]), inner("one.md", "marl")]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.readable("pack.bb", 1)?;
    let first = rig.read()?;
    assert_eq!((first.failures, first.reading.entered, texts(&rig, "pack.bb")?), (1, all(1), texts_of("pack.bb", [1])));
    let again = rig.read()?;
    assert_eq!((again.failures, again.reading.entered, asked(&rig).len()), (1, all(0), 1));
    assert_eq!(texts(&rig, "pack.bb")?, texts_of("pack.bb", [1]));
    Ok(())
}

#[test]
fn a_record_of_a_page_that_is_asked_for_no_more_does_not_keep_a_store_from_healing() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.read()?;
    let mut rows = PageRows::default();
    rows.keep(page_read(row(&rig.kit, "a.aa")?.content, 9, PageEnd::Whole));
    add_layer(&rig.kit, &rows)?;
    rig.kit.tree.put("note.md", "granite");
    rig.read()?;
    let last = rig.kit.collection.snapshot().manifest().segments.len().checked_sub(1).ok_or("a segment")?;
    give_up(&rig.kit, last)?;
    rig.kit.tree.refuse(&["a.aa"]);
    rig.read()?;
    let lacking = rig.kit.collection.snapshot().manifest().lacking;
    assert_eq!((lacking, rig.kit.found("granite")?.len()), (false, 1));
    Ok(())
}

#[test]
fn whether_a_page_is_read_is_told_without_reading_what_was_read_of_it() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 9)?;
    let mut seeded = Seeded::new(9);
    for number in 1..=8 {
        let letters = (0..WORDY).map(|_| letter(&mut seeded));
        rig.lot("a.aa", number, PageLot::Read(whole(&letters.collect::<String>())))?;
    }
    rig.holding("a.aa", &[9])?;
    scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored(&rig, "a.aa", 1..=9).is_ok_and(|read| read.len() == 8) || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    rig.line.recall().end();
    let rig = restarted(rig)?;
    let rig = ReadingRig { unread: Some("the model is gone".to_owned()), ..rig };
    let before = bytes_read(&rig.kit.files.faults);
    assert_eq!(rig.read()?.reading.held, back(1, 1));
    let read = bytes_read(&rig.kit.files.faults).saturating_sub(before);
    assert!(read < u64::try_from(WORDY)?, "{read} bytes, less than one of the eight texts");
    Ok(())
}
