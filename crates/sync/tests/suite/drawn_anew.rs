use std::thread::scope;

use sift_core::fields::{FieldValue, PAGES};
use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageEnd, PageToRead, PageView, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};
use sift_store::records::{PageOutcome, PageRecord, PageSpan, PagedDocument};
use sift_store::totals::PageSum;
use sift_testkit::converter::{change, draw_as, nest};
use sift_testkit::drawer::DrawLot;
use sift_testkit::pages::{PageRows, page_read};
use sift_testkit::reader::{PageLot, describe_figure, figure_name, whole};

use crate::nested::{Tested, inner, outer};
use crate::paged::{add_layer, assert_pages_add_up, row, scan};
use crate::reading_ends::{begun, ended};
use crate::reading_rig::{ReadingRig, reading_rig};

const NEWER: u64 = 2;
const NONE: PageSum = PageSum { documents: 0, pages: 0 };
const HIGH: [u8; 4] = [8, 40, 64, 64];
const LOW: [u8; 4] = [8, 8, 64, 32];

fn renewed(rig: &ReadingRig) {
    change(&rig.converter, "aa", NEWER);
    draw_as(&rig.converter, NEWER);
}

fn text(rig: &ReadingRig, path: &str) -> Tested<String> {
    Ok(rig.kit.read(&format!("kit/{path}"), 1 << 16)?.text)
}

fn assert_settled(rig: &ReadingRig) -> Tested {
    rig.kit.sync()?;
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals.waiting, totals.to_place), (NONE, NONE));
    let (converted, drawn) = (rig.converter.calls().len(), rig.drawer.calls().len());
    let again = rig.kit.sync()?;
    assert_eq!((again.changed, again.failures, rig.read()?.read), (0, 0, 0));
    assert_eq!((rig.converter.calls().len(), rig.drawer.calls().len()), (converted, drawn));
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
    nest(&rig.converter, "a.aa", vec![Readout { fields, body, to_read, source, ..outer("") }]);
    rig.kit.tree.put("a.aa", "the bytes of a.aa");
}

#[test]
fn a_page_that_could_not_be_drawn_is_asked_again_once_the_drawing_has_changed() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("ends before its last pixel".to_owned()));
    rig.kit.sync()?;
    let first = rig.read()?;
    assert_eq!((first.read, first.refused, rig.waiting()), (1, 1, 0));
    rig.kit.sync()?;
    renewed(&rig);
    rig.readable("b.aa", 1)?;
    rig.drawer.page("a.aa", 2, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    rig.kit.sync()?;
    assert_eq!(rig.waiting(), 2);
    let second = rig.read()?;
    assert_eq!((second.read, second.refused, rig.waiting()), (2, 0, 0));
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa\n\n~ a.aa text 1\n\n~ b.aa text 1");
    Ok(())
}

#[test]
fn a_page_that_looks_as_before_asks_no_model_again_and_is_found_all_the_while() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 3)?;
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    let (before, asked) = (text(&rig, "a.aa")?, rig.asked());
    renewed(&rig);
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?, rig.waiting()), (before.clone(), 3));
    assert_eq!(rig.read()?.read, 3);
    assert_eq!((rig.asked(), rig.waiting()), (asked, 0));
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, before);
    Ok(())
}

#[test]
fn a_page_inside_another_file_is_asked_again_like_one_of_its_own() -> Tested {
    let rig = reading_rig(2)?;
    let deck = scan(inner("deck.md", "cover of the deck"), 2, &[1, 2]);
    let photo = scan(inner("photo.md", "a photo"), 1, &[1]);
    nest(&rig.converter, "pack.aa", vec![outer("the list"), deck, photo]);
    rig.kit.tree.put("pack.aa", "the bytes of the pack");
    rig.readable("pack.aa#deck.md", 2)?;
    for (name, page) in [("pack.aa#deck.md", 2), ("pack.aa#photo.md", 1)] {
        rig.drawer.page(name, page, DrawLot::Undrawn("ends before its last pixel".to_owned()));
    }
    rig.kit.sync()?;
    let first = rig.read()?;
    assert_eq!((first.read, first.refused, rig.waiting()), (1, 2, 0));
    rig.kit.sync()?;
    renewed(&rig);
    for (name, page) in [("pack.aa#deck.md", 2), ("pack.aa#photo.md", 1)] {
        rig.drawer.page(name, page, DrawLot::Like { file: "pack.aa#deck.md".to_owned(), number: 1 });
    }
    rig.kit.sync()?;
    assert_eq!(rig.waiting(), 3);
    let second = rig.read()?;
    assert_eq!((second.read, second.refused, rig.waiting()), (3, 0, 0));
    assert_settled(&rig)?;
    let told = "cover of the deck\n\n~ pack.aa#deck.md text 1\n\n~ pack.aa#deck.md text 1";
    assert_eq!(text(&rig, "pack.aa#deck.md")?, told);
    assert_eq!(text(&rig, "pack.aa#photo.md")?, "a photo\n\n~ pack.aa#deck.md text 1");
    Ok(())
}

#[test]
fn a_page_that_was_wrongly_drawn_empty_is_read_once_it_is_drawn_right() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Blank);
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa");
    renewed(&rig);
    rig.readable("b.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    rig.kit.sync()?;
    assert_eq!(rig.read()?.read, 1);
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
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    assert_eq!(text(&rig, "a.aa")?, "amber\n\n~ the low quay\n\nbasalt\n\ncedar");
    renewed(&rig);
    figured(&rig, vec![figure(1, HIGH)?, figure(2, LOW)?]);
    shows(1, "high.aa");
    shows(2, "low.aa");
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?.as_str(), rig.waiting()), ("amber\n\nbasalt\n\ncedar", 2));
    assert_eq!(rig.read()?.read, 2);
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "amber\n\n~ the high quay\n\nbasalt\n\n~ the low quay\n\ncedar");
    Ok(())
}

#[test]
fn a_figure_that_kept_its_place_keeps_its_words_while_it_is_drawn_anew() -> Tested {
    let rig = reading_rig(2)?;
    figured(&rig, vec![figure(1, LOW)?]);
    describe_figure(rig.line.fake(), figure_name("a.aa", 1, 1), PageLot::Read(whole("the low quay")));
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    renewed(&rig);
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?.as_str(), rig.waiting()), ("amber\n\n~ the low quay\n\nbasalt\n\ncedar", 1));
    rig.read()?;
    assert_settled(&rig)
}

#[test]
fn a_reader_whose_drawing_stayed_asks_for_no_page_again() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("ends before its last pixel".to_owned()));
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    let drawn = rig.drawer.calls().len();
    change(&rig.converter, "aa", NEWER);
    rig.kit.sync()?;
    assert_eq!((rig.waiting(), rig.read()?.read, rig.drawer.calls().len()), (0, 0, drawn));
    assert_settled(&rig)
}

#[test]
fn pages_read_before_and_after_the_drawing_alone_changed_are_counted_and_found_together() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    for page in [2, 3] {
        rig.lot("a.aa", page, PageLot::Held(whole(&format!("a.aa text {page}"))))?;
    }
    rig.kit.sync()?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(2).len(), 2);
        rig.line.recall().begin("a sync was asked for");
        rig.line.fake().end();
        ended(reading)
    })?;
    assert_eq!((told.read, rig.waiting()), (1, 2));
    draw_as(&rig.converter, NEWER);
    rig.kit.sync()?;
    rig.line.recall().end();
    rig.readable("a.aa", 3)?;
    assert_eq!(rig.read()?.read, 2);
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals.read, totals.waiting, totals.to_place), (3, NONE, PageSum { documents: 1, pages: 3 }));
    let whole = "cover of a.aa\n\n~ a.aa text 1\n\n~ a.aa text 2\n\n~ a.aa text 3";
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?.as_str(), rig.waiting()), (whole, 1));
    assert_eq!(rig.read()?.read, 1);
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, whole);
    assert_eq!(rig.asked().iter().filter(|page| page.as_str() == "a.aa page 1").count(), 1);
    Ok(())
}

#[test]
fn pages_read_after_the_drawing_alone_changed_are_found_though_more_were_placed_before() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 36)?;
    for page in [33, 34] {
        rig.lot("a.aa", page, PageLot::Held(whole(&format!("a.aa text {page}"))))?;
    }
    rig.kit.sync()?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(33).len(), 33);
        rig.line.recall().begin("a sync was asked for");
        rig.line.fake().end();
        ended(reading)
    })?;
    assert_eq!((told.read, rig.waiting()), (32, 4));
    rig.kit.sync()?;
    assert!(text(&rig, "a.aa")?.ends_with("~ a.aa text 32"));
    draw_as(&rig.converter, NEWER);
    rig.kit.sync()?;
    rig.line.recall().end();
    rig.readable("a.aa", 36)?;
    rig.read()?;
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals.read, totals.waiting, totals.to_place), (36, NONE, PageSum { documents: 1, pages: 4 }));
    rig.kit.sync()?;
    assert!(text(&rig, "a.aa")?.ends_with("~ a.aa text 35\n\n~ a.aa text 36"));
    Ok(())
}

#[test]
fn a_page_that_waits_though_another_model_refused_it_is_drawn_once() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    let (document, mut rows) = (row(&rig.kit, "a.aa")?, PageRows::default());
    for page in [1, 2] {
        let outcome = PageOutcome::Refused { reason: "is no page".to_owned() };
        rows.keep(PageRecord { outcome, ..page_read(document.content, page, PageEnd::Whole) }, b"");
    }
    let waiting = vec![PageSpan { first: 1, last: 1, cause: ReadingCause::Wordless }];
    rows.note(PagedDocument { waiting, refused: 1, ..document });
    add_layer(&rig.kit, &rows)?;
    assert_eq!(rig.read()?.read, 2);
    assert_eq!(rig.drawer.calls().into_iter().flat_map(|call| call.pages).collect::<Vec<u32>>(), [1, 2]);
    Ok(())
}

#[test]
fn a_page_that_was_read_and_can_be_drawn_no_more_keeps_its_words() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    renewed(&rig);
    rig.readable("b.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("is damaged".to_owned()));
    rig.kit.sync()?;
    let second = rig.read()?;
    assert_eq!((second.read, second.refused, rig.waiting()), (1, 1, 0));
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
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    renewed(&rig);
    rig.drawer.page("a.aa", 1, DrawLot::Undrawn("is damaged".to_owned()));
    rig.kit.sync()?;
    rig.read()?;
    assert_eq!(rig.texts("a.aa")?, ["1 refused: is damaged"]);
    assert_settled(&rig)
}

#[test]
fn a_figure_that_can_be_drawn_no_more_is_not_given_the_words_of_another() -> Tested {
    let rig = reading_rig(2)?;
    figured(&rig, vec![figure(1, LOW)?]);
    describe_figure(rig.line.fake(), figure_name("a.aa", 1, 1), PageLot::Read(whole("the low quay")));
    rig.kit.sync()?;
    rig.read()?;
    renewed(&rig);
    figured(&rig, vec![figure(1, HIGH)?]);
    rig.drawer.figure(figure_name("a.aa", 1, 1), DrawLot::Undrawn("is damaged".to_owned()));
    rig.kit.sync()?;
    assert_eq!(rig.read()?.refused, 1);
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "amber\n\nbasalt\n\ncedar");
    Ok(())
}

#[test]
fn what_was_read_of_pages_that_no_longer_wait_is_not_counted() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 3)?;
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    renewed(&rig);
    nest(&rig.converter, "a.aa", vec![scan(outer("cover of a.aa, and what it says"), 3, &[3])]);
    rig.kit.sync()?;
    assert_eq!(rig.read()?.read, 1);
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals.read, totals.to_place), (1, PageSum { documents: 1, pages: 1 }));
    assert_settled(&rig)?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa, and what it says\n\n~ a.aa text 3");
    Ok(())
}
