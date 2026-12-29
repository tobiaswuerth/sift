use std::error::Error;
use std::fs;

use sift_engine::call::Wait;
use sift_engine::engine::Engine;
use sift_engine::page_reply::PagesTold;
use sift_testkit::clock::until;
use sift_testkit::reader::{PageLot, whole};

use crate::rig::{Tested, answered, read, searching};
use crate::scans::{A_SECOND, Scans, detail, drawing_pdf, only, pdf_of, waits, whole_pages};
use sift_sync::HeldBack;

const ROOM: usize = 1 << 12;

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
    assert_eq!((synced.pages, synced.fault), (whole_pages(1), None));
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
    assert_eq!((synced.pages, synced.fault), (whole_pages(2), None));
    let seen = detail(&engine, "scans")?;
    assert_eq!((seen.described.documents, seen.described.passages, seen.pages.read), (2, 1, 2));
    assert_eq!(found(&engine, "text")?.len(), 1);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, PagesTold::default());
    assert_eq!(scans.fake.asked(2).len(), 2);
    Ok(())
}

#[test]
fn a_scan_enters_as_soon_as_it_is_read_while_others_of_its_collection_are_still_read() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp", "b.bmp"])?;
    scans.hold("b.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    until(|| found(&engine, "text").is_ok_and(|found| found.len() == 1));
    let left = HeldBack { documents: 1, pages_left: 1 };
    until(|| {
        scans.rig.clock.advance(A_SECOND);
        detail(&engine, "scans").is_ok_and(|seen| (seen.pages.told.held, seen.pages.read) == (left, 1))
    });
    scans.fake.let_go("b.bmp", 1);
    waits(&engine, "scans", |pages| *pages == whole_pages(2));
    assert_eq!(found(&engine, "text")?.len(), 2);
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
    assert_eq!((synced.failures, synced.pages), (0, whole_pages(1)));
    let text = read(&engine, &["scans/report.pdf"], ROOM)?.read.pop().ok_or("a document")?.text;
    let expected = "Tides at the northern quay\nwere measured for a day\n\n~ a chart with its highest bar at noon\n\n\
                    Figure 1: a day of tides\nand its highest water";
    assert_eq!(text, expected);
    assert_eq!(found(&engine, "noon")?, ["scans/report.pdf:4-5 p1 true"]);
    assert_eq!(found(&engine, "northern")?, ["scans/report.pdf:1-3 p1 false"]);
    Ok(())
}
