use std::error::Error;
use std::fs;

use sift_engine::call::Wait;
use sift_engine::engine::Engine;
use sift_search::answer::VersionShown;
use sift_testkit::reader::{PageLot, whole};
use sift_testkit::scan::scanned;

use crate::rig::{Tested, answered, read, searching};
use crate::scans::{Scans, drawing_pdf, only, pdf_of, text_of};

const ROOM: usize = 1 << 12;
const NOT_READ: &str = "1 page is not read, as no reading model was set: set one and sync again";

fn refused(engine: &Engine, pointer: &str) -> Result<String, Box<dyn Error>> {
    Ok(read(engine, &[pointer], ROOM)?.failed.pop().ok_or("a pointer that was not read")?.reason)
}

#[test]
fn a_document_without_text_says_whether_its_pages_were_read_refused_or_never_asked() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp", "b.bmp"])?;
    scans.lot("a.bmp", PageLot::Read(whole("![]()")))?;
    scans.lot("b.bmp", PageLot::Refused)?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Pages)?;
    assert_eq!(refused(&engine, "scans/a.bmp")?, format!("`scans/a.bmp` holds no text: {NOT_READ}"));
    scans.reader()?;
    only(&engine, "scans", Wait::Pages)?;
    let read = "`scans/a.bmp` holds no text: the reading model read its pages and found none";
    assert_eq!(refused(&engine, "scans/a.bmp")?, read);
    let why = refused(&engine, "scans/b.bmp")?;
    assert!(why.starts_with("`scans/b.bmp` holds no text: its page could not be read: ") && why.len() > 60, "{why}");
    Ok(())
}

#[test]
fn an_older_version_that_is_read_or_found_says_that_a_newer_one_is_held_for_any_of_its_files() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &["a.bmp"])?;
    fs::copy(folder.join("a.bmp"), folder.join("b.bmp"))?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Pages)?;
    let versions = || {
        let hit = answered(&engine, &searching(&["text"], &["scans"], ROOM))?.hits.pop().ok_or("a hit")?;
        let mut lines = read(&engine, &["scans/a.bmp", "scans/b.bmp"], ROOM)?.read.into_iter();
        let mut version = || Ok::<_, Box<dyn Error>>(lines.next().ok_or("a document")?.version);
        Ok::<_, Box<dyn Error>>([hit.version, version()?, version()?])
    };
    assert_eq!(versions()?, [VersionShown::Newest; 3]);
    scans.lot("c.bmp", PageLot::Held(whole(&text_of("c.bmp"))))?;
    fs::write(folder.join("b.bmp"), scanned("c.bmp")?)?;
    fs::write(folder.join("d.bmp"), scanned("c.bmp")?)?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(versions()?, [VersionShown::NewerHeld, VersionShown::Newest, VersionShown::NewerHeld]);
    let held = "`scans/d.bmp` is held until its pages are read: `sift status` says how far they are";
    assert_eq!(refused(&engine, "scans/d.bmp")?, held);
    let unknown = "no document `scans/none.bmp` is held: take the pointer from a search hit";
    assert_eq!(refused(&engine, "scans/none.bmp")?, unknown);
    scans.fake.let_go("c.bmp", 1);
    Ok(())
}

#[test]
fn a_pdf_of_pages_on_which_nothing_is_drawn_is_empty_and_asks_for_no_reading_model() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &[])?;
    let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>";
    let pages = "<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
    let blank = pdf_of(["<< /Type /Catalog /Pages 2 0 R >>", pages, page].map(str::to_owned).to_vec());
    fs::write(folder.join("blank.pdf"), blank)?;
    scans.reader()?;
    let engine = scans.engine_with(drawing_pdf(&scans)?)?;
    only(&engine, "scans", Wait::Pages)?;
    let said = "`scans/blank.pdf` is empty: it holds no text to read";
    assert_eq!((refused(&engine, "scans/blank.pdf")?, scans.fake.asked(0)), (said.to_owned(), Vec::new()));
    Ok(())
}
