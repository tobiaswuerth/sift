use sift_convert::ConvertFault;
use sift_core::fields::{FieldValue, PAGES, PICTURES_LEFT_OUT};
use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageToRead, PageView, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};
use sift_testkit::converter::lay;
use sift_testkit::drawer::DrawLot;
use sift_testkit::reader::{PageLot, describe_figure, figure_name, whole};

use crate::nested::{Tested, outer};
use crate::paged::assert_pages_add_up;
use crate::reading_rig::{ReadingRig, Titling, asked, reading_rig, records, sum, text};

fn paragraph(text: &str, page: u32) -> Piece {
    Piece { kind: Kind::Paragraph, text: text.to_owned(), place: Some(Place::Page(page)), marked: false }
}

fn figure(page: u32, part: u32, above: u32) -> Tested<PageToRead> {
    let area = PageArea::new(8, 8, 64, 64).ok_or("an area")?;
    Ok(PageToRead { view: PageView { page, part, area }, cause: ReadingCause::Figure, above })
}

fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

fn report(rig: &ReadingRig, name: &str, pages: &[(u32, &str)], to_read: Vec<PageToRead>) {
    let blocks = pages.iter().map(|(page, text)| paragraph(text, *page)).collect();
    let source = Some(ContentHash::of(format!("{name} {}", to_read.len()).as_bytes()));
    let fields = vec![field(PAGES, "9"), field(PICTURES_LEFT_OUT, "3")];
    lay(&rig.converter, name, vec![Readout { fields, body: Body::Blocks(blocks), to_read, source, ..outer("") }]);
    rig.kit.tree.put(name, &format!("the bytes of {name}"));
}

fn described(rig: &ReadingRig, name: &str, figures: &[(u32, u32, &str)]) {
    for (page, part, text) in figures {
        describe_figure(rig.line.fake(), figure_name(name, *page, *part), PageLot::Read(whole(text)));
    }
}

#[test]
fn a_figure_on_a_page_of_text_is_described_at_its_place_with_the_mark_and_the_text_stays() -> Tested {
    let rig = reading_rig(4)?;
    let pages = [(1, "amber"), (2, "basalt"), (2, "Figure 1: the tides"), (3, "cedar")];
    report(&rig, "a.aa", &pages, vec![figure(2, 1, 1)?, figure(3, 1, 1)?]);
    described(&rig, "a.aa", &[(2, 1, ""), (3, 1, "a quay in fog")]);
    let tides = Titling { label: "paragraph_title", title: "Tides", body: "a chart with its peak at noon" };
    rig.line.headed(&figure_name("a.aa", 2, 1), &tides);
    assert_eq!(rig.read()?.reading.entered.read, 2);
    assert_eq!(asked(&rig), [figure_name("a.aa", 2, 1), figure_name("a.aa", 3, 1)]);
    let expected = "amber\n\nbasalt\n\n~ Tides\n\n~ a chart with its peak at noon\n\nFigure 1: the tides\n\ncedar\n\n~ a quay in fog";
    assert_eq!(text(&rig, "a.aa")?, expected);
    let hits = |word: &str| -> Tested<Vec<(String, String, bool)>> {
        let hits = rig.kit.search(word, 1 << 14)?.hits;
        Ok(hits.into_iter().map(|hit| (hit.at, hit.under, hit.marked)).collect())
    };
    assert_eq!(hits("peak")?, [("kit/a.aa:5-8".to_owned(), "p2".to_owned(), true)]);
    assert_eq!(hits("cedar")?.into_iter().map(|(_, _, marked)| marked).collect::<Vec<bool>>(), [false]);
    assert_pages_add_up(&rig.kit, "after the reading")
}

#[test]
fn a_figure_is_kept_by_its_part_and_what_a_bound_left_out_is_counted() -> Tested {
    let rig = reading_rig(4)?;
    report(&rig, "a.aa", &[(1, "amber")], vec![figure(1, 1, 0)?, figure(1, 2, 1)?]);
    described(&rig, "a.aa", &[(1, 1, "first"), (1, 2, "second")]);
    rig.read()?;
    let totals = || rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals().owed, totals().left_out, totals().read), (sum(0, 0), sum(1, 3), 2));
    let kept: Vec<(u32, u32)> = records(&rig, "a.aa")?.iter().map(|one| (one.key.page, one.key.part)).collect();
    assert_eq!((kept, text(&rig, "a.aa")?.as_str()), (vec![(1, 1), (1, 2)], "~ first\n\namber\n\n~ second"));
    rig.kit.tree.put("left.bin", "");
    rig.kit.tree.remove("a.aa");
    rig.read()?;
    assert_eq!((totals().left_out, totals().read), (sum(0, 0), 0));
    Ok(())
}

#[test]
fn the_same_picture_on_several_pages_is_read_once_and_said_once_in_a_document() -> Tested {
    let rig = reading_rig(1)?;
    let figures = (1..=3).map(|page| figure(page, 1, 1)).collect::<Tested<Vec<_>>>()?;
    report(&rig, "a.aa", &[(1, "amber"), (2, "basalt"), (3, "cedar")], figures);
    described(&rig, "a.aa", &[(3, 1, "another")]);
    rig.readable("logo.aa", 1)?;
    for page in [1, 2] {
        rig.drawer.figure(figure_name("a.aa", page, 1), DrawLot::Like { file: "logo.aa".to_owned(), number: 1 });
    }
    assert_eq!((rig.read()?.reading.entered.read, asked(&rig).len()), (3, 2));
    assert_eq!(text(&rig, "a.aa")?, "amber\n\n~ logo.aa text 1\n\nbasalt\n\ncedar\n\n~ another");
    Ok(())
}

#[test]
fn whole_pages_are_drawn_before_the_figures_of_a_file_and_never_in_one_window() -> Tested {
    let rig = reading_rig(1)?;
    let whole_pages = [2, 4].map(|page| PageToRead::whole(page, ReadingCause::Wordless));
    let figures = (1..=10).map(|part| figure(3, part, 0)).collect::<Tested<Vec<_>>>()?;
    let [second, fourth] = whole_pages;
    report(&rig, "a.aa", &[(3, "amber")], [vec![second], figures, vec![fourth]].concat());
    rig.readable("a.aa", 4)?;
    for part in 1..=10 {
        described(&rig, "a.aa", &[(3, part, &format!("figure {part}"))]);
    }
    assert_eq!(rig.read()?.reading.entered.read, 12);
    let windows: Vec<Vec<u32>> = rig.drawer.calls().into_iter().map(|call| call.pages).collect();
    assert_eq!(windows, [vec![2, 4], vec![3; 8], vec![3; 2]]);
    let placed = text(&rig, "a.aa")?;
    assert!(placed.starts_with("~ a.aa text 2\n\n~ figure 1\n\n~ figure 2\n\n"), "{placed}");
    assert!(placed.ends_with("~ figure 10\n\namber\n\n~ a.aa text 4"), "{placed}");
    Ok(())
}

#[test]
fn a_file_that_is_refused_as_a_whole_refuses_its_figures_too() -> Tested {
    let rig = reading_rig(1)?;
    let figures = (1..=9).map(|part| figure(1, part, 0)).collect::<Tested<Vec<_>>>()?;
    report(&rig, "a.aa", &[(1, "amber")], figures);
    rig.drawer.refuse_file("a.aa", ConvertFault::Refused("is locked".to_owned()));
    let report = rig.read()?.reading.entered;
    assert_eq!((report.read, report.refused), (0, 9));
    assert_eq!(rig.read()?.unchanged, 1);
    assert_eq!(text(&rig, "a.aa")?, "amber");
    Ok(())
}

#[test]
fn a_file_whose_figures_stop_the_drawer_eight_times_is_left_at_that() -> Tested {
    let rig = reading_rig(1)?;
    let figures = (1..=10).map(|part| figure(1, part, 0)).collect::<Tested<Vec<_>>>()?;
    report(&rig, "a.aa", &[(1, "amber")], figures);
    for part in 1..=10 {
        rig.drawer.figure(figure_name("a.aa", 1, part), DrawLot::Stops(ConvertFault::Ended("it ended".to_owned())));
    }
    let report = rig.read()?.reading.entered;
    assert_eq!((report.read, report.refused), (0, 10));
    Ok(())
}

#[test]
fn a_figure_that_looks_like_a_whole_page_is_read_once_with_it() -> Tested {
    let rig = reading_rig(1)?;
    let to_read = vec![PageToRead::whole(2, ReadingCause::Wordless), figure(3, 1, 0)?];
    report(&rig, "a.aa", &[(3, "amber")], to_read);
    rig.readable("a.aa", 2)?;
    rig.drawer.figure(figure_name("a.aa", 3, 1), DrawLot::Like { file: "a.aa".to_owned(), number: 2 });
    assert_eq!((rig.read()?.reading.entered.read, asked(&rig).len()), (2, 1));
    Ok(())
}
