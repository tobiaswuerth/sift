use std::error::Error;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_engine::call::{Call, Wait};
use sift_engine::engine::Engine;
use sift_engine::reply::{PagesReading, PagesWaiting};
use sift_testkit::clock::until;
use sift_testkit::reader::{PageLot, whole};
use sift_testkit::scan::scanned;

use crate::rig::{Tested, answered, listed, read, searching};
use crate::scans::{A_TURN, Scans, detail, drawing_pdf, only, pdf_of, waits};

const DONE: PagesWaiting = PagesWaiting { documents: 0, pages: 0, reading: PagesReading::Idle };
const ROOM: usize = 1 << 12;

struct Counted {
    engine: Engine,
    begun: Arc<AtomicUsize>,
}

pub(crate) fn found(engine: &Engine, word: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let hits = answered(engine, &searching(&[word], &["scans"], ROOM))?.hits;
    Ok(hits.into_iter().map(|hit| format!("{} {} {}", hit.at, hit.under, hit.marked)).collect())
}

#[test]
fn what_a_model_read_of_a_scan_is_found_at_its_page_with_the_mark_once_the_wait_for_pages_ends() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.lot("a.bmp", PageLot::Read(whole("# Tides\n\nthe estuary at dusk")))?;
    scans.reader()?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.pages, synced.fault), (DONE, None));
    assert_eq!(found(&engine, "estuary")?, ["scans/a.bmp:1-3 p1 > Tides true"]);
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    Ok(())
}

#[test]
fn a_scan_in_which_the_model_found_only_a_picture_is_read_and_gives_no_passage() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp", "b.bmp"])?;
    scans.lot("a.bmp", PageLot::Read(whole("![]()")))?;
    scans.reader()?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.pages, synced.fault), (DONE, None));
    let seen = detail(&engine, "scans")?;
    assert_eq!((seen.described.documents, seen.described.passages, seen.pages.read), (2, 1, 2));
    assert_eq!(found(&engine, "text")?.len(), 1);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, DONE);
    assert_eq!(scans.fake.asked(2).len(), 2);
    Ok(())
}

#[test]
fn a_long_reading_pauses_after_its_turn_so_that_what_was_read_so_far_is_found() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp", "b.bmp", "c.bmp"])?;
    for (file, word) in [("a.bmp", "amber"), ("b.bmp", "basalt"), ("c.bmp", "cedar")] {
        scans.lot(file, PageLot::Held(whole(word)))?;
    }
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    let let_go = |count: usize| {
        let asked = scans.fake.asked(count).pop().unwrap_or_default();
        scans.fake.let_go(asked.trim_end_matches(" page 1"), 1);
    };
    let_go(1);
    assert_eq!(scans.fake.asked(2).len(), 2);
    scans.rig.clock.advance(A_TURN);
    until(|| detail(&engine, "scans").is_ok_and(|seen| seen.pages.read == 1));
    let_go(2);
    assert_eq!(scans.fake.asked(3).len(), 3);
    let words: Vec<&str> = ["amber", "basalt", "cedar"]
        .into_iter()
        .filter(|word| found(&engine, word).is_ok_and(|found| !found.is_empty()))
        .collect();
    assert_eq!((words.len(), detail(&engine, "scans")?.pages.waiting.pages), (2, 1));
    let_go(3);
    until(|| ["amber", "basalt", "cedar"].iter().all(|word| found(&engine, word).is_ok_and(|found| found.len() == 1)));
    waits(&engine, "scans", |pages| *pages == DONE);
    Ok(())
}

#[test]
fn a_scan_that_arrives_while_pages_are_placed_is_read_without_another_call() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.lot("b.bmp", PageLot::Read(whole("basalt")))?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    fs::write(folder.join("b.bmp"), scanned("b.bmp")?)?;
    scans.fake.let_go("a.bmp", 1);
    until(|| found(&engine, "basalt").is_ok_and(|found| found.len() == 1));
    assert_eq!(detail(&engine, "scans")?.pages.read, 2);
    Ok(())
}

fn counted(scans: &Scans, refused: usize) -> Result<Counted, Box<dyn Error>> {
    let mut chosen = scans.options()?;
    let (standard, begun) = (Arc::clone(&chosen.starter), Arc::new(AtomicUsize::new(0)));
    let count = Arc::clone(&begun);
    chosen.starter = Arc::new(move |name, work| {
        if name.starts_with("sift-sync") && count.fetch_add(1, Ordering::SeqCst).saturating_add(1) == refused {
            return Err(std::io::Error::other("the test refuses to start it"));
        }
        standard(name, work)
    });
    Ok(Counted { engine: scans.engine_with(chosen)?, begun })
}

#[test]
fn where_the_sync_that_places_pages_cannot_start_the_wait_ends_with_the_reason() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let Counted { engine, .. } = counted(&scans, 2)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    let why = "what was read is not found yet, and the next `sift sync` puts it in place: no thread could be started for \
               the sync: the test refuses to start it";
    assert_eq!(synced.pages.reading, PagesReading::Ended(why.to_owned()));
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, DONE);
    assert_eq!(found(&engine, "text")?.len(), 1);
    Ok(())
}

#[test]
fn where_no_page_was_read_no_further_sync_is_begun() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.lot("a.bmp", PageLot::Refused)?;
    scans.reader()?;
    let Counted { engine, begun } = counted(&scans, 0)?;
    assert_eq!((only(&engine, "scans", Wait::Pages)?.pages, begun.load(Ordering::SeqCst)), (DONE, 1));
    Ok(())
}

fn begun_after(end: impl FnOnce(&Scans, &Engine) -> Tested) -> Result<usize, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let Counted { engine, begun } = counted(&scans, 0)?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    end(&scans, &engine)?;
    scans.fake.let_go("a.bmp", 1);
    scans.rig.clock.advance(A_TURN);
    until(|| !engine.idle().is_zero());
    Ok(begun.load(Ordering::SeqCst))
}

#[test]
fn what_was_read_is_placed_neither_in_a_collection_that_was_removed_nor_after_a_stop() -> Tested {
    let removed = begun_after(|scans, engine| {
        scans.rig.configure(|config| config.collections.clear())?;
        assert_eq!(listed(engine)?, []);
        Ok(())
    })?;
    let stopped = begun_after(|_, engine| Ok(engine.call(&Call::Stop).map(drop)?))?;
    assert_eq!((removed, stopped), (1, 1));
    Ok(())
}

const REPORT: &str = "BT /F1 12 Tf 14 TL 72 740 Td (Tides at the northern quay) Tj T* (were measured for a day) Tj ET \
                      BT /F1 12 Tf 14 TL 72 380 Td (Figure 1: a day of tides) Tj T* (and its highest water) Tj ET ";
const BARS: &str = "90 420 m 400 420 l S 0.2 0.4 0.8 rg 100 420 m 100 500 110 540 130 540 c 150 540 160 500 160 420 c f \
                    180 420 m 180 600 190 640 210 640 c 230 640 240 600 240 420 c f \
                    260 420 m 260 460 270 480 290 480 c 310 480 320 460 320 420 c f";

fn paper() -> String {
    let content = format!("{REPORT}{BARS}");
    pdf_of(vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
    ])
}

#[test]
fn what_a_model_read_of_a_figure_in_a_pdf_is_found_beside_the_text_of_its_page() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &[])?;
    fs::write(folder.join("report.pdf"), paper())?;
    scans.fake.stranger(PageLot::Read(whole("a chart with its highest bar at noon")));
    scans.reader()?;
    let engine = scans.engine_with(drawing_pdf(&scans)?)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.failures, synced.pages), (0, DONE));
    let text = read(&engine, &["scans/report.pdf"], ROOM)?.read.pop().ok_or("a document")?.text;
    let expected = "Tides at the northern quay\nwere measured for a day\n\n~ a chart with its highest bar at noon\n\n\
                    Figure 1: a day of tides\nand its highest water";
    assert_eq!(text, expected);
    assert_eq!(found(&engine, "noon")?, ["scans/report.pdf:4-5 p1 true"]);
    assert_eq!(found(&engine, "northern")?, ["scans/report.pdf:1-3 p1 false"]);
    Ok(())
}
