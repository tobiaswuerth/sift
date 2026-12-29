use std::thread::scope;

use sift_core::fields::{FieldValue, PAGES};
use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageToRead, PageView, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};
use sift_store::readings::ReadingStep;
use sift_sync::ReadingTold;
use sift_testkit::clock::until;
use sift_testkit::converter::{change, draw_as, lay, nest};
use sift_testkit::drawer::DrawLot;
use sift_testkit::reader::{PageLot, describe_figure, figure_name, whole};

use crate::kept_readings::overlaid;
use crate::nested::{Tested, inner, outer};
use crate::paged::{assert_pages_add_up, scan};
use crate::reading_rig::{
    ReadingRig, all, asked, begun, ended, held, listed, pages_of, reading_rig, refusals, stored, text, texts, texts_of,
};

const NEWER: u64 = 2;
const HIGH: [u8; 4] = [8, 40, 64, 64];
const LOW: [u8; 4] = [8, 8, 64, 32];

fn renewed(rig: &ReadingRig) {
    for extension in ["aa", "bb"] {
        change(&rig.converter, extension, NEWER);
    }
    draw_as(&rig.converter, NEWER);
}

fn assert_settled(rig: &ReadingRig) -> Tested {
    let (converted, drawn) = (rig.converter.calls().len(), rig.drawer.calls().len());
    let again = rig.read()?;
    assert_eq!((again.changed, again.failures, again.reading), (0, 0, ReadingTold::default()));
    assert_eq!((rig.converter.calls().len(), rig.drawer.calls().len()), (converted, drawn));
    assert_eq!((held(rig)?, rig.kit.collection.snapshot().manifest().totals.owed.pages), (Vec::new(), 0));
    assert_pages_add_up(&rig.kit, "after the pages were drawn anew")
}

fn figure(part: u32, [left, bottom, right, top]: [u8; 4]) -> Tested<PageToRead> {
    let area = PageArea::new(left, bottom, right, top).ok_or("an area")?;
    Ok(PageToRead { view: PageView { page: 1, part, area }, cause: ReadingCause::Figure, above: part })
}

fn figured(rig: &ReadingRig, to_read: Vec<PageToRead>) {
    let paragraph =
        |text: &str| Piece { kind: Kind::Paragraph, text: text.to_owned(), place: Some(Place::Page(1)), marked: false };
    let body = Body::Blocks(["amber", "basalt", "cedar"].map(paragraph).to_vec());
    let source = Some(ContentHash::of(b"the bytes of the file"));
    let fields = vec![FieldValue { name: PAGES.to_owned(), value: "1".to_owned() }];
    lay(&rig.converter, "a.aa", vec![Readout { fields, body, to_read, source, ..outer("") }]);
    rig.kit.tree.put("a.aa", "the bytes of a.aa");
}

#[test]
fn a_page_that_could_not_be_drawn_is_asked_again_once_the_drawing_has_changed() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("ends before its last pixel".to_owned()));
    let first = rig.read()?.reading.entered;
    assert_eq!((first.read, first.refused), (1, 1));
    renewed(&rig);
    rig.readable("b.aa", 1)?;
    rig.drawer.page("a.aa", 2, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    let second = rig.read()?.reading.entered;
    assert_eq!((second.read, second.refused), (2, 0));
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa\n\n~ a.aa text 1\n\n~ b.aa text 1");
    Ok(())
}

#[test]
fn a_page_that_looks_as_before_asks_no_model_again_and_is_found_all_the_while() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 3)?;
    rig.read()?;
    let (before, first) = (text(&rig, "a.aa")?, asked(&rig));
    renewed(&rig);
    rig.readable("b.aa", 1)?;
    rig.holding("b.aa", &[1])?;
    rig.drawer.page("a.aa", 2, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| asked(&rig).len() == 4 && listed(&rig).documents == 1 || reading.is_finished());
        assert_eq!(text(&rig, "a.aa").map_err(|failure| failure.to_string())?, before);
        rig.line.let_go("b.aa", 1);
        ended(reading)
    })?;
    assert_eq!((report.reading.entered.read, report.changed, first.len()), (3, 0, 3));
    let before = before.replace("a.aa text 2", "b.aa text 1");
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, before);
    Ok(())
}

#[test]
fn a_page_inside_another_file_is_asked_again_like_one_of_its_own() -> Tested {
    let rig = reading_rig(2)?;
    let deck = scan(inner("deck.md", "cover of the deck"), 2, &[1, 2]);
    let photo = scan(inner("photo.md", "a photo"), 1, &[1]);
    nest(&rig.converter, "pack.bb", vec![outer("the list"), deck, photo]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.readable("pack.bb#deck.md", 2)?;
    for (name, page) in [("pack.bb#deck.md", 2), ("pack.bb#photo.md", 1)] {
        rig.drawer.page(name, page, DrawLot::Undrawn("ends before its last pixel".to_owned()));
    }
    let first = rig.read()?.reading.entered;
    assert_eq!((first.read, first.refused), (1, 2));
    renewed(&rig);
    for (name, page) in [("pack.bb#deck.md", 2), ("pack.bb#photo.md", 1)] {
        rig.drawer.page(name, page, DrawLot::Like { file: "pack.bb#deck.md".to_owned(), number: 1 });
    }
    let second = rig.read()?.reading.entered;
    assert_eq!((second.read, second.refused), (3, 0));
    assert_settled(&rig)?;
    let told = "cover of the deck\n\n~ pack.bb#deck.md text 1\n\n~ pack.bb#deck.md text 1";
    assert_eq!(text(&rig, "pack.bb#deck.md")?, told);
    assert_eq!(text(&rig, "pack.bb#photo.md")?, "a photo\n\n~ pack.bb#deck.md text 1");
    Ok(())
}

#[test]
fn a_page_that_was_wrongly_drawn_empty_is_read_once_it_is_drawn_right() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Blank);
    rig.read()?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa");
    renewed(&rig);
    rig.readable("b.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    assert_eq!(rig.read()?.reading.entered.read, 1);
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa\n\n~ b.aa text 1");
    Ok(())
}

#[test]
fn what_was_read_of_one_figure_never_stands_at_another_that_a_newer_reader_found_first() -> Tested {
    let rig = reading_rig(2)?;
    figured(&rig, vec![figure(1, LOW)?]);
    let shows = |part, file: &str| {
        let lot = DrawLot::Like { file: file.to_owned(), number: 1 };
        rig.drawer.figure(figure_name("a.aa", 1, part), lot);
    };
    rig.lot("low.aa", 1, PageLot::Read(whole("the low quay")))?;
    rig.lot("high.aa", 1, PageLot::Read(whole("the high quay")))?;
    shows(1, "low.aa");
    rig.read()?;
    assert_eq!(text(&rig, "a.aa")?, "amber\n\n~ the low quay\n\nbasalt\n\ncedar");
    renewed(&rig);
    figured(&rig, vec![figure(1, HIGH)?, figure(2, LOW)?]);
    shows(1, "high.aa");
    shows(2, "low.aa");
    assert_eq!(rig.read()?.reading.entered.read, 2);
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "amber\n\n~ the high quay\n\nbasalt\n\n~ the low quay\n\ncedar");
    Ok(())
}

#[test]
fn a_held_scan_is_drawn_again_once_the_drawing_has_changed_and_what_was_read_of_it_is_kept() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    rig.holding("a.aa", &[2])?;
    scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored(&rig, "a.aa", [1, 3]).is_ok_and(|read| !read.is_empty()) || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    rig.line.recall().end();
    rig.line.end();
    rig.readable("a.aa", 3)?;
    draw_as(&rig.converter, NEWER);
    let first = pages_of("a.aa", [1]).concat();
    assert_eq!((rig.read()?.reading.entered.read, texts(&rig, "a.aa")?), (3, texts_of("a.aa", 1..=3)));
    assert_eq!((asked(&rig).iter().filter(|page| **page == first).count(), rig.converter.calls().len()), (1, 1));
    assert_settled(&rig)
}

#[test]
fn a_reader_whose_drawing_stayed_asks_for_no_page_again() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("ends before its last pixel".to_owned()));
    rig.read()?;
    let drawn = rig.drawer.calls().len();
    change(&rig.converter, "aa", NEWER);
    assert_eq!((rig.read()?.reading.held.documents, rig.drawer.calls().len()), (0, drawn));
    assert_settled(&rig)
}

#[test]
fn a_page_that_was_read_and_can_be_drawn_no_more_keeps_its_words() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 2)?;
    rig.read()?;
    renewed(&rig);
    rig.readable("b.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("is damaged".to_owned()));
    assert_eq!(rig.read()?.reading.entered, all(2));
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals.read, totals.refused), (2, 0));
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa\n\n~ b.aa text 1\n\n~ a.aa text 2");
    Ok(())
}

#[test]
fn a_page_that_was_read_as_empty_and_can_be_drawn_no_more_says_why() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Blank);
    rig.read()?;
    renewed(&rig);
    rig.drawer.page("a.aa", 1, DrawLot::Undrawn("is damaged".to_owned()));
    rig.read()?;
    assert_eq!(refusals(&rig, "a.aa")?, ["1: is damaged"]);
    assert_settled(&rig)
}

#[test]
fn a_figure_that_can_be_drawn_no_more_is_not_given_the_words_of_another() -> Tested {
    let rig = reading_rig(2)?;
    figured(&rig, vec![figure(1, LOW)?]);
    describe_figure(rig.line.fake(), figure_name("a.aa", 1, 1), PageLot::Read(whole("the low quay")));
    rig.read()?;
    renewed(&rig);
    figured(&rig, vec![figure(1, HIGH)?]);
    rig.drawer.figure(figure_name("a.aa", 1, 1), DrawLot::Undrawn("is damaged".to_owned()));
    assert_eq!(rig.read()?.reading.entered.refused, 1);
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "amber\n\nbasalt\n\ncedar");
    Ok(())
}

#[test]
fn what_was_read_of_pages_that_no_longer_wait_is_not_counted() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 3)?;
    rig.read()?;
    renewed(&rig);
    lay(&rig.converter, "a.aa", vec![scan(outer("cover of a.aa, and what it says"), 3, &[3])]);
    assert_eq!(rig.read()?.reading.entered.read, 1);
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!(totals.read, 1);
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa, and what it says\n\n~ a.aa text 3");
    Ok(())
}

#[test]
fn a_scan_that_is_converted_anew_and_whose_reading_is_damaged_is_held_until_that_page_was_read_again() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.read()?;
    overlaid(&rig, ReadingStep::Region(0), b"\x05no frame")?;
    change(&rig.converter, "aa", NEWER);
    rig.holding("a.aa", &[1])?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig).documents == 1 && asked(&rig).len() == 3 || reading.is_finished());
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!((report.reading.entered, asked(&rig)), (all(2), pages_of("a.aa", [1, 2, 1])));
    assert_eq!((held(&rig)?, texts(&rig, "a.aa")?), (Vec::new(), texts_of("a.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_scan_that_is_converted_anew_without_a_reading_model_keeps_what_was_read_and_what_was_refused_of_it() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("ends before its last pixel".to_owned()));
    rig.read()?;
    change(&rig.converter, "aa", NEWER);
    let calls = rig.converter.calls().len();
    rig.kit.sync()?;
    assert_eq!(rig.converter.calls().len(), calls + 1);
    assert_eq!((texts(&rig, "a.aa")?, held(&rig)?), (texts_of("a.aa", [1]), Vec::new()));
    assert_eq!(refusals(&rig, "a.aa")?, ["2: ends before its last pixel"]);
    Ok(())
}
