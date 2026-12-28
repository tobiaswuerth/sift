use sift_convert::ConvertFault;
use sift_core::fields::{FieldValue, PAGES, PICTURES_LEFT_OUT};
use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageTask, PageToRead, PageView, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};
use sift_store::totals::PageSum;
use sift_testkit::converter::nest;
use sift_testkit::drawer::DrawLot;
use sift_testkit::reader::{PageLot, describe_figure, figure_name, whole};

use crate::nested::{Tested, outer};
use crate::paged::{assert_pages_add_up, packed, row};
use crate::placed_pages::lay_parts;
use crate::reading_rig::{ReadingRig, Titling, reading_rig};

const NONE: PageSum = PageSum { documents: 0, pages: 0 };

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
    nest(&rig.converter, name, vec![Readout { fields, body: Body::Blocks(blocks), to_read, source, ..outer("") }]);
    rig.kit.tree.put(name, &format!("the bytes of {name}"));
}

fn described(rig: &ReadingRig, name: &str, figures: &[(u32, u32, &str)]) {
    for (page, part, text) in figures {
        describe_figure(rig.line.fake(), figure_name(name, *page, *part), PageLot::Read(whole(text)));
    }
}

fn text(rig: &ReadingRig, path: &str) -> Tested<String> {
    Ok(rig.kit.read(&format!("kit/{path}"), 1 << 16)?.text)
}

#[test]
fn a_figure_on_a_page_of_text_is_described_at_its_place_with_the_mark_and_the_text_stays() -> Tested {
    let rig = reading_rig(4)?;
    let pages = [(1, "amber"), (2, "basalt"), (2, "Figure 1: the tides"), (3, "cedar")];
    report(&rig, "a.aa", &pages, vec![figure(2, 1, 1)?, figure(3, 1, 1)?]);
    described(&rig, "a.aa", &[(2, 1, ""), (3, 1, "a quay in fog")]);
    let tides = Titling { label: "paragraph_title", title: "Tides", body: "a chart with its peak at noon" };
    rig.line.headed(&figure_name("a.aa", 2, 1), &tides);
    rig.kit.sync()?;
    let before = text(&rig, "a.aa")?;
    assert_eq!((before.as_str(), rig.waiting()), ("amber\n\nbasalt\n\nFigure 1: the tides\n\ncedar", 2));
    assert_eq!(rig.read()?.read, 2);
    assert_eq!(rig.asked(), [figure_name("a.aa", 2, 1), figure_name("a.aa", 3, 1)]);
    rig.kit.sync()?;
    let expected = "amber\n\nbasalt\n\n~ Tides\n\n~ a chart with its peak at noon\n\nFigure 1: the tides\n\ncedar\n\n~ a quay in fog";
    assert_eq!(text(&rig, "a.aa")?, expected);
    let hits = |word: &str| -> Tested<Vec<(String, String, bool)>> {
        let hits = rig.kit.search(word, 1 << 14)?.hits;
        Ok(hits.into_iter().map(|hit| (hit.at, hit.under, hit.marked)).collect())
    };
    assert_eq!(hits("peak")?, [("kit/a.aa:5-8".to_owned(), "p2".to_owned(), true)]);
    assert_eq!(hits("cedar")?.into_iter().map(|(_, _, marked)| marked).collect::<Vec<bool>>(), [false]);
    assert_pages_add_up(&rig.kit, "after the placing")
}

#[test]
fn a_figure_is_kept_by_its_part_and_its_task_and_what_a_bound_left_out_is_counted() -> Tested {
    let rig = reading_rig(4)?;
    report(&rig, "a.aa", &[(1, "amber")], vec![figure(1, 1, 0)?, figure(1, 2, 1)?]);
    described(&rig, "a.aa", &[(1, 1, "first"), (1, 2, "second")]);
    rig.kit.sync()?;
    let totals = || rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals().waiting, totals().left_out), (sum(1, 2), sum(1, 3)));
    rig.read()?;
    let snapshot = rig.kit.collection.snapshot();
    let records = snapshot.pages().records(rig.kit.collection.working(), &row(&rig.kit, "a.aa")?.content)?;
    let kept: Vec<(u32, u32, PageTask)> = records.iter().map(|one| (one.key.page, one.key.part, one.by.task)).collect();
    assert_eq!(kept, [(1, 1, PageTask::Figure), (1, 2, PageTask::Figure)]);
    assert_eq!((totals().waiting, totals().to_place), (NONE, sum(1, 2)));
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?.as_str(), totals().to_place), ("~ first\n\namber\n\n~ second", NONE));
    rig.kit.tree.put("left.bin", "");
    rig.kit.tree.remove("a.aa");
    rig.kit.sync()?;
    assert_eq!((totals().left_out, totals().read), (NONE, 0));
    Ok(())
}

const fn sum(documents: u64, pages: u64) -> PageSum {
    PageSum { documents, pages }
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
    rig.kit.sync()?;
    assert_eq!((rig.read()?.read, rig.asked().len()), (3, 2));
    rig.kit.sync()?;
    assert_eq!(text(&rig, "a.aa")?, "amber\n\n~ logo.aa text 1\n\nbasalt\n\ncedar\n\n~ another");
    assert_eq!(rig.kit.collection.snapshot().manifest().totals.to_place, NONE);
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
    rig.kit.sync()?;
    assert_eq!(rig.read()?.read, 12);
    let windows: Vec<Vec<u32>> = rig.drawer.calls().into_iter().map(|call| call.pages).collect();
    assert_eq!(windows, [vec![2, 4], vec![3; 8], vec![3; 2]]);
    rig.kit.sync()?;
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
    rig.kit.sync()?;
    let report = rig.read()?;
    assert_eq!((report.read, report.refused, rig.waiting()), (0, 9, 0));
    assert_eq!(rig.kit.sync()?.unchanged, 1);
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
    rig.kit.sync()?;
    let report = rig.read()?;
    assert_eq!((report.read, report.refused, rig.waiting()), (0, 10, 0));
    Ok(())
}

#[test]
fn a_figure_is_placed_though_one_before_it_still_waits() -> Tested {
    let rig = reading_rig(1)?;
    let figures = (1..=40).map(|part| figure(1, part, 0)).collect::<Tested<Vec<_>>>()?;
    report(&rig, "a.aa", &[(1, "amber")], figures.clone());
    rig.kit.sync()?;
    let read = figures.into_iter().map(|figure| figure.view).filter(|view| (2..35).contains(&view.part));
    lay_parts(
        &rig,
        "a.aa",
        read.map(|view| Ok((view, packed(&format!("figure {}", view.part))?))).collect::<Tested<_>>()?,
    )?;
    rig.kit.sync()?;
    let placed = text(&rig, "a.aa")?;
    assert!(placed.starts_with("~ figure 2\n\n~ figure 3\n\n") && placed.ends_with("~ figure 34\n\namber"), "{placed}");
    Ok(())
}

#[test]
fn a_figure_that_looks_like_a_whole_page_is_read_by_its_own_task() -> Tested {
    let rig = reading_rig(1)?;
    let to_read = vec![PageToRead::whole(2, ReadingCause::Wordless), figure(3, 1, 0)?];
    report(&rig, "a.aa", &[(3, "amber")], to_read);
    rig.readable("a.aa", 2)?;
    rig.drawer.figure(figure_name("a.aa", 3, 1), DrawLot::Like { file: "a.aa".to_owned(), number: 2 });
    rig.kit.sync()?;
    assert_eq!((rig.read()?.read, rig.asked().len()), (2, 2));
    Ok(())
}
