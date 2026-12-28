use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::{Body, Readout};

use crate::office::{Tested, placed};
use crate::pdf_kit::{assembled, content, page_dictionary, read_pdf, stream};

const FIRST_PAGE: usize = 4;
const FONT: &[u8] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

#[derive(Clone, Copy)]
enum Target {
    Page(usize),
    Action(usize),
    Nowhere,
    Dangling,
}

struct Entry {
    level: usize,
    title: &'static str,
    target: Target,
}

const fn entry(level: usize, title: &'static str, target: Target) -> Entry {
    Entry { level, title, target }
}

const fn page_object(number: usize) -> usize {
    number.saturating_sub(1).saturating_mul(2).saturating_add(FIRST_PAGE)
}

fn aimed(target: Target) -> String {
    match target {
        Target::Page(number) => format!(" /Dest [{} 0 R /Fit]", page_object(number)),
        Target::Action(number) => format!(" /A << /S /GoTo /D [{} 0 R /Fit] >>", page_object(number)),
        Target::Nowhere => String::new(),
        Target::Dangling => " /Dest [999 0 R /Fit]".to_owned(),
    }
}

fn parent(entries: &[Entry], index: usize) -> Option<usize> {
    let level = entries.get(index)?.level;
    (0..index).rev().find(|before| entries.get(*before).is_some_and(|above| above.level.saturating_add(1) == level))
}

fn named(label: &str, object: Option<usize>) -> String {
    object.map_or_else(String::new, |number| format!(" /{label} {number} 0 R"))
}

fn linked(root: usize, entries: &[Entry]) -> Vec<Vec<u8>> {
    let object = |index: usize| root.saturating_add(1).saturating_add(index);
    let parents: Vec<Option<usize>> = (0..entries.len()).map(|index| parent(entries, index)).collect();
    let children = |of: Option<usize>| -> Vec<usize> {
        (0..entries.len()).filter(|index| parents.get(*index).copied() == Some(of)).collect()
    };
    let ends = |of: Option<usize>| {
        let held = children(of);
        format!(
            "{}{}",
            named("First", held.first().map(|first| object(*first))),
            named("Last", held.last().map(|last| object(*last)))
        )
    };
    let mut objects = vec![format!("<< /Type /Outlines{} >>", ends(None)).into_bytes()];
    for (index, held) in entries.iter().enumerate() {
        let above = parents.get(index).copied().flatten();
        let beside = children(above);
        let place = beside.iter().position(|other| *other == index).unwrap_or(0);
        let before = place.checked_sub(1).and_then(|at| beside.get(at)).map(|other| object(*other));
        let after = beside.get(place.saturating_add(1)).map(|other| object(*other));
        let item = format!(
            "<< /Title ({}) /Parent {} 0 R{}{}{}{} >>",
            held.title,
            above.map_or(root, object),
            named("Prev", before),
            named("Next", after),
            ends(Some(index)),
            aimed(held.target)
        );
        objects.push(item.into_bytes());
    }
    objects
}

fn paged(pages: &[&[&str]], root: usize) -> Vec<Vec<u8>> {
    let kids: Vec<String> = (1..=pages.len()).map(|number| format!("{} 0 R", page_object(number))).collect();
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R /Outlines {root} 0 R >>").into_bytes(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes(),
        FONT.to_vec(),
    ];
    for (number, lines) in (1..).zip(pages) {
        let lines: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
        objects.push(page_dictionary(Some(page_object(number).saturating_add(1))).into_bytes());
        objects.push(stream("", &content(&lines)));
    }
    objects
}

fn outlined(pages: &[&[&str]], entries: &[Entry]) -> Vec<u8> {
    let root = page_object(pages.len().saturating_add(1));
    let mut objects = paged(pages, root);
    objects.extend(linked(root, entries));
    assembled(&objects, "")
}

fn blocks_of(bytes: Vec<u8>) -> Tested<Vec<Piece>> {
    let readouts = read_pdf("plan.pdf", Sent::Bytes(bytes))?;
    let [Readout { body: Body::Blocks(blocks), .. }] = readouts.as_slice() else { return Err("one readout".into()) };
    Ok(blocks.clone())
}

const FIRST: &[&str] = &["Harbor plan", "1 Introduction", "The pier of Northvale.", "METHODS", "We count boats."];
const SECOND: &[&str] = &["More counting.", "Data", "Boats by day.", "Closing words"];

#[test]
fn a_file_with_an_outline_gives_each_heading_where_its_line_stands_on_its_page() -> Tested<()> {
    let entries = [
        entry(1, "Introduction", Target::Page(1)),
        entry(1, "2   Methods", Target::Action(1)),
        entry(2, "2.1 Data", Target::Page(2)),
        entry(1, "Appendix", Target::Page(2)),
    ];
    let expected = vec![
        placed(1, Kind::Paragraph, "Harbor plan"),
        placed(1, Kind::Heading(1), "1 Introduction"),
        placed(1, Kind::Paragraph, "The pier of Northvale."),
        placed(1, Kind::Heading(1), "METHODS"),
        placed(1, Kind::Paragraph, "We count boats."),
        placed(2, Kind::Paragraph, "More counting."),
        placed(2, Kind::Heading(2), "Data"),
        placed(2, Kind::Heading(1), "Appendix"),
        placed(2, Kind::Paragraph, "Boats by day.\nClosing words"),
    ];
    assert_eq!(blocks_of(outlined(&[FIRST, SECOND], &entries))?, expected);
    Ok(())
}

#[test]
fn a_title_is_sought_from_the_heading_before_it_on_and_a_number_alone_names_no_line() -> Tested<()> {
    let entries = [
        entry(1, "Methods", Target::Page(1)),
        entry(1, "Introduction", Target::Page(1)),
        entry(1, "7", Target::Page(2)),
        entry(1, "Boats  by   day.", Target::Page(2)),
    ];
    let expected = vec![
        placed(1, Kind::Paragraph, "Harbor plan\n1 Introduction\nThe pier of Northvale."),
        placed(1, Kind::Heading(1), "METHODS"),
        placed(1, Kind::Heading(1), "Introduction"),
        placed(1, Kind::Paragraph, "We count boats."),
        placed(2, Kind::Heading(1), "7"),
        placed(2, Kind::Paragraph, "12"),
        placed(2, Kind::Heading(1), "Boats by day."),
    ];
    assert_eq!(blocks_of(outlined(&[FIRST, &["12", "Boats by day."]], &entries))?, expected);
    Ok(())
}

#[test]
fn a_bookmark_without_a_page_of_the_file_or_without_a_title_gives_no_heading() -> Tested<()> {
    let entries = [
        entry(1, "Nowhere", Target::Nowhere),
        entry(1, "Dangling", Target::Dangling),
        entry(1, "Beyond", Target::Page(9)),
        entry(1, "  ", Target::Page(1)),
        entry(2, "Data", Target::Page(1)),
    ];
    let expected = vec![
        placed(1, Kind::Paragraph, "More counting."),
        placed(1, Kind::Heading(2), "Data"),
        placed(1, Kind::Paragraph, "Boats by day.\nClosing words"),
    ];
    assert_eq!(blocks_of(outlined(&[SECOND], &entries))?, expected);
    Ok(())
}

#[test]
fn a_heading_deeper_than_six_levels_is_of_the_sixth() -> Tested<()> {
    let titles = ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"];
    let entries: Vec<Entry> = (1..).zip(titles).map(|(level, title)| entry(level, title, Target::Page(1))).collect();
    let levels = [1, 2, 3, 4, 5, 6, 6, 6];
    let mut expected: Vec<Piece> =
        levels.into_iter().zip(titles).map(|(level, title)| placed(1, Kind::Heading(level), title)).collect();
    expected.push(placed(1, Kind::Paragraph, "Only words"));
    assert_eq!(blocks_of(outlined(&[&["Only words"]], &entries))?, expected);
    Ok(())
}

#[test]
fn an_outline_that_loops_gives_each_heading_once() -> Tested<()> {
    let mut objects = paged(&[&["Only words"]], 6);
    objects.push(b"<< /Type /Outlines /First 7 0 R /Last 8 0 R >>".to_vec());
    objects.push(b"<< /Title (Loop) /Parent 6 0 R /Next 8 0 R /First 7 0 R /Last 7 0 R /Dest [4 0 R /Fit] >>".to_vec());
    objects.push(b"<< /Title (Back) /Parent 6 0 R /Prev 7 0 R /Next 7 0 R /First 6 0 R /Dest [4 0 R /Fit] >>".to_vec());
    let expected = vec![
        placed(1, Kind::Heading(1), "Loop"),
        placed(1, Kind::Heading(1), "Back"),
        placed(1, Kind::Paragraph, "Only words"),
    ];
    assert_eq!(blocks_of(assembled(&objects, ""))?, expected);
    Ok(())
}

#[test]
fn of_an_outline_longer_than_4096_bookmarks_the_first_4096_are_read() -> Tested<()> {
    let entries: Vec<Entry> = (0..4_100).map(|_| entry(1, "Again", Target::Page(1))).collect();
    let blocks = blocks_of(outlined(&[&["Only words"]], &entries))?;
    let headings = blocks.iter().filter(|block| block.kind == Kind::Heading(1) && block.text == "Again").count();
    assert_eq!((headings, blocks.len()), (4_096, 4_097));
    Ok(())
}
