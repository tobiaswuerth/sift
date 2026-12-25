use std::collections::BTreeMap;

use sift_convert::{FigureRead, FileRead, PageRead, woven};
use sift_core::page::{PageEnd, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_testkit::seeded::Seeded;

const CAUSES: [ReadingCause; 4] =
    [ReadingCause::Wordless, ReadingCause::Unseen, ReadingCause::Garbled, ReadingCause::Pictured];
const ENDS: [PageEnd; 3] = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];

fn piece(kind: Kind, text: &str, number: u32) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Page(number)), marked: false }
}

fn held(text: &str, number: u32) -> Piece {
    piece(Kind::Paragraph, text, number)
}

fn marked(kind: Kind, text: &str, number: u32) -> Piece {
    Piece { marked: true, ..piece(kind, text, number) }
}

fn read(cause: ReadingCause, text: &str) -> PageRead {
    PageRead { cause, end: PageEnd::Whole, text: text.to_owned() }
}

fn one(number: u32, page: PageRead) -> FileRead {
    FileRead { pages: BTreeMap::from([(number, page)]), ..FileRead::default() }
}

fn figure(above: u32, text: &str) -> FigureRead {
    FigureRead { above, end: PageEnd::Whole, text: text.to_owned() }
}

fn figured(number: u32, figures: Vec<FigureRead>) -> FileRead {
    FileRead { figures: BTreeMap::from([(number, figures)]), ..FileRead::default() }
}

#[test]
fn figures_stand_at_their_place_in_the_text_in_whatever_order_they_are_named() {
    let file = || vec![held("one", 1), held("two", 1), held("three", 1)];
    let figures = vec![figure(2, "late"), figure(0, "first"), figure(2, "later"), figure(1, "early"), figure(9, "end")];
    let said: Vec<String> = woven(file(), &figured(1, figures)).into_iter().map(|piece| piece.text).collect();
    assert_eq!(said, ["first", "one", "early", "two", "late", "later", "three", "end"]);
}

#[test]
fn a_page_without_words_gets_its_text_between_its_neighbours_with_the_page_and_the_mark() {
    let file = vec![held("amber one", 1), held("cedar three", 3)];
    let pages = one(2, read(ReadingCause::Wordless, "# Basalt\n\nbasalt two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n"));
    let expected = vec![
        held("amber one", 1),
        marked(Kind::Heading(1), "Basalt", 2),
        marked(Kind::Paragraph, "basalt two", 2),
        marked(Kind::Table, "| a | b |\n|---|---|\n| 1 | 2 |", 2),
        held("cedar three", 3),
    ];
    assert_eq!(woven(file, &pages), expected);
}

#[test]
fn pages_before_the_first_and_after_the_last_block_of_a_file_find_their_place() {
    let named = |number| (number, read(ReadingCause::Wordless, &format!("page {number}")));
    let pages = FileRead { pages: BTreeMap::from([1, 3].map(named)), ..FileRead::default() };
    let expected = vec![marked(Kind::Paragraph, "page 1", 1), held("held", 2), marked(Kind::Paragraph, "page 3", 3)];
    assert_eq!(woven(vec![held("held", 2)], &pages), expected);
}

#[test]
fn a_note_without_a_page_stays_first() {
    let note = Piece { place: None, ..held("one page of the PDF could not be read", 1) };
    let pages = one(1, read(ReadingCause::Wordless, "amber"));
    assert_eq!(woven(vec![note.clone()], &pages), vec![note, marked(Kind::Paragraph, "amber", 1)]);
}

#[test]
fn what_was_read_takes_the_place_of_hidden_and_of_garbled_text_but_for_the_headings_of_the_outline() {
    for cause in [ReadingCause::Unseen, ReadingCause::Garbled] {
        let file = vec![piece(Kind::Heading(2), "3. The Gate", 7), held("teh gaet is clsoed", 7)];
        let pages = one(7, read(cause, "above\n\n# 3 The gate\n\nthe gate is closed"));
        let expected = vec![
            marked(Kind::Paragraph, "above", 7),
            piece(Kind::Heading(2), "3. The Gate", 7),
            marked(Kind::Paragraph, "the gate is closed", 7),
        ];
        assert_eq!(woven(file, &pages), expected, "{cause:?}");
    }
}

#[test]
fn a_page_read_in_part_or_read_as_empty_takes_no_text_away() {
    let file = || vec![held("hidden words of the scan", 7)];
    let cut = PageRead { end: PageEnd::AtBound, ..read(ReadingCause::Unseen, "hidden wo") };
    let expected = vec![held("hidden words of the scan", 7), marked(Kind::Paragraph, "hidden wo", 7)];
    assert_eq!(woven(file(), &one(7, cut)), expected);
    assert_eq!(woven(file(), &one(7, read(ReadingCause::Unseen, " \n"))), file());
}

#[test]
fn a_page_read_without_a_letter_or_a_digit_changes_nothing_and_one_with_either_takes_the_place_of_hidden_text() {
    let file = || vec![held("hidden words of the scan", 7)];
    for cause in [ReadingCause::Unseen, ReadingCause::Garbled] {
        for mute in ["![]()", "![]()\n\n![]()", "\u{2}![]()\u{3}", "- . . .", "\u{2014}"] {
            assert_eq!(woven(file(), &one(7, read(cause, mute))), file(), "{cause:?} {mute}");
            assert_eq!(woven(Vec::new(), &one(7, read(cause, mute))), [], "{cause:?} {mute}");
        }
        for told in ["![a quay in fog]()", "12", "Harbor report\u{2}![]()", "\u{6f22}"] {
            let pieces = woven(file(), &one(7, read(cause, told)));
            assert!(!pieces.is_empty() && pieces.iter().all(|piece| piece.marked), "{cause:?} {told}");
        }
    }
}

#[test]
fn a_figure_read_without_a_letter_or_a_digit_leaves_no_block_and_a_picture_beside_words_keeps_its_place() {
    let file = || vec![held("first", 4), held("second", 4)];
    for mute in ["![]()", "\u{2014}\n\n![]()"] {
        assert_eq!(woven(file(), &figured(4, vec![figure(1, mute)])), file(), "{mute}");
    }
    let expected = [marked(Kind::Paragraph, "the quay", 4), marked(Kind::Paragraph, "![]()", 4)];
    assert_eq!(woven(Vec::new(), &one(4, read(ReadingCause::Wordless, "the quay\n\n![]()"))), expected);
}

#[test]
fn on_a_page_that_is_mostly_a_picture_the_text_of_the_file_stays_and_is_not_said_twice() {
    let file = vec![held("Figure 4: the harbor\nin winter", 7), held("page 7 of 9", 7)];
    let pages = one(7, read(ReadingCause::Pictured, "ships at anchor\n\nFigure 4: the harbor in winter\n\n12 ships"));
    let expected = vec![
        marked(Kind::Paragraph, "ships at anchor", 7),
        held("Figure 4: the harbor\nin winter", 7),
        held("page 7 of 9", 7),
        marked(Kind::Paragraph, "12 ships", 7),
    ];
    assert_eq!(woven(file, &pages), expected);
}

#[test]
fn a_number_that_was_read_is_never_taken_for_another_number_of_the_file() {
    let file = vec![piece(Kind::Heading(2), "12", 1), held("40 %", 1)];
    let expected = [&file[..], &[marked(Kind::Heading(2), "13", 1), marked(Kind::Paragraph, "60 %", 1)]].concat();
    assert_eq!(woven(file, &one(1, read(ReadingCause::Pictured, "## 13\n\n60 %"))), expected);
}

#[test]
fn a_heading_of_the_outline_is_the_same_with_and_without_its_number() {
    let file = vec![piece(Kind::Heading(1), "2.1 Tides", 1)];
    let expected = [&file[..], &[marked(Kind::Paragraph, "amber", 1)]].concat();
    assert_eq!(woven(file, &one(1, read(ReadingCause::Garbled, "# Tides\n\namber"))), expected);
}

#[test]
fn a_page_that_ended_in_a_loop_keeps_one_copy_and_any_other_every_row() {
    let text = "| amber | 1 |\n".repeat(120);
    let looped = PageRead { end: PageEnd::InLoop, ..read(ReadingCause::Wordless, &text) };
    assert_eq!(woven(Vec::new(), &one(1, looped)), vec![marked(Kind::Table, "| amber | 1 |", 1)]);
    for end in [PageEnd::Whole, PageEnd::AtBound] {
        let page = PageRead { end, ..read(ReadingCause::Wordless, &text) };
        assert_eq!(woven(Vec::new(), &one(1, page)), vec![marked(Kind::Table, text.trim_end(), 1)]);
    }
}

#[test]
fn a_loop_that_ended_too_short_to_be_told_from_a_table_stays_as_it_was_read() {
    let looped = PageRead { end: PageEnd::InLoop, ..read(ReadingCause::Wordless, "amber\namber\n") };
    assert_eq!(woven(Vec::new(), &one(1, looped)), vec![marked(Kind::Paragraph, "amber\namber", 1)]);
}

fn drawn_file(seeded: &mut Seeded, pages: u32) -> Vec<Piece> {
    let mut file = Vec::new();
    for number in 1..=pages {
        for _ in 0..seeded.below(4) {
            let words = seeded.below(6).saturating_add(1);
            let kind = if seeded.below(4) == 0 { Kind::Heading(2) } else { Kind::Paragraph };
            file.push(piece(kind, &seeded.words(words), number));
        }
    }
    file
}

fn drawn_figures(seeded: &mut Seeded) -> Vec<FigureRead> {
    let mut above = 0;
    let mut figures = Vec::new();
    for _ in 0..seeded.below(3) {
        above = u32::try_from(seeded.below(3)).unwrap_or(0).saturating_add(above);
        figures.push(figure(above, &seeded.note(1)));
    }
    figures
}

fn drawn_pages(seeded: &mut Seeded, pages: u32) -> FileRead {
    let mut read = FileRead::default();
    for number in 1..=pages {
        let (cause, end) = (seeded.below(4), seeded.below(3));
        if seeded.below(2) == 0 {
            let cause = CAUSES.into_iter().nth(usize::try_from(cause).unwrap_or(0)).unwrap_or(ReadingCause::Unseen);
            let end = ENDS.into_iter().nth(usize::try_from(end).unwrap_or(0)).unwrap_or(PageEnd::Whole);
            read.pages.insert(number, PageRead { cause, end, text: seeded.note(2) });
        } else {
            read.figures.insert(number, drawn_figures(seeded));
        }
    }
    read
}

const fn number(piece: &Piece) -> u32 {
    if let Some(Place::Page(number)) = piece.place { number } else { 0 }
}

#[test]
fn what_was_read_of_a_figure_stands_among_the_paragraphs_of_its_page_with_the_mark() {
    let file = vec![held("amber", 1), held("basalt", 2), held("cedar", 2), held("delta", 3)];
    let figures =
        vec![figure(1, "a chart of tides\n\n| a | b |\n|---|---|\n| 1 | 2 |"), figure(1, "a quay"), figure(2, "end")];
    let expected = vec![
        held("amber", 1),
        held("basalt", 2),
        marked(Kind::Paragraph, "a chart of tides", 2),
        marked(Kind::Table, "| a | b |\n|---|---|\n| 1 | 2 |", 2),
        marked(Kind::Paragraph, "a quay", 2),
        held("cedar", 2),
        marked(Kind::Paragraph, "end", 2),
        held("delta", 3),
    ];
    assert_eq!(woven(file, &figured(2, figures)), expected);
}

#[test]
fn a_heading_inside_a_figure_is_no_heading_of_the_document() {
    let expected =
        vec![marked(Kind::Paragraph, "Tides", 1), marked(Kind::Paragraph, "high at noon", 1), held("amber", 1)];
    assert_eq!(woven(vec![held("amber", 1)], &figured(1, vec![figure(0, "# Tides\n\nhigh at noon")])), expected);
}

#[test]
fn a_figure_that_ended_in_a_loop_keeps_one_copy_and_one_beyond_the_page_stands_at_its_end() {
    let looped = FigureRead { end: PageEnd::InLoop, ..figure(9, &"| amber | 1 |\n".repeat(120)) };
    let expected = vec![held("basalt", 1), marked(Kind::Table, "| amber | 1 |", 1)];
    assert_eq!(woven(vec![held("basalt", 1)], &figured(1, vec![looped])), expected);
}

#[test]
fn a_piece_that_names_an_earlier_page_than_the_one_before_it_keeps_its_place() {
    let file = vec![held("second", 2), held("first", 1), held("third", 3)];
    assert_eq!(woven(file.clone(), &FileRead::default()), file);
}

#[test]
fn whatever_was_read_the_text_of_the_file_stays_in_its_order_and_pages_follow_each_other() {
    let mut seeded = Seeded::new(588);
    for round in 0..500 {
        let pages = u32::try_from(seeded.below(9)).unwrap_or(0);
        let (file, read) = (drawn_file(&mut seeded, pages), drawn_pages(&mut seeded, pages));
        let whole = woven(file.clone(), &read);
        let replaced = |piece: &&Piece| {
            let page = read.pages.get(&number(piece)).filter(|page| page.end == PageEnd::Whole);
            page.is_some_and(|page| matches!(page.cause, ReadingCause::Unseen | ReadingCause::Garbled))
        };
        let stays = |piece: &&Piece| matches!(piece.kind, Kind::Heading(_)) || !replaced(piece);
        let kept: Vec<&Piece> = whole.iter().filter(|piece| !piece.marked).collect();
        assert_eq!(kept, file.iter().filter(stays).collect::<Vec<_>>(), "round {round}");
        assert!(whole.is_sorted_by_key(number), "round {round}");
        assert!(whole.iter().filter(|piece| piece.marked).all(|piece| (1..=pages).contains(&number(piece))));
        assert_eq!(woven(whole.clone(), &read), whole, "round {round}: twice");
    }
}
