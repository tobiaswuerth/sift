use std::collections::BTreeMap;

use sift_convert::{FigureRead, FileRead, PageRead, woven};
use sift_core::page::{FOOTER_BEGIN, HEADER_END, PageEnd, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_testkit::seeded::Seeded;

fn page(header: &str, body: &str, footer: &str) -> String {
    format!("{header}{HEADER_END}{body}{FOOTER_BEGIN}{footer}")
}

fn scan(text: &str) -> PageRead {
    PageRead { cause: ReadingCause::Wordless, end: PageEnd::Whole, text: text.to_owned() }
}

fn read(pages: Vec<PageRead>) -> FileRead {
    FileRead { pages: (1..).zip(pages).collect(), ..FileRead::default() }
}

fn scans(texts: &[String]) -> FileRead {
    read(texts.iter().map(|text| scan(text)).collect())
}

fn said(file: Vec<Piece>, read: &FileRead) -> Vec<String> {
    let line = |piece: Piece| match piece.place {
        Some(Place::Page(number)) => format!("{number} {}", piece.text),
        _ => piece.text,
    };
    woven(file, read).into_iter().map(line).collect()
}

fn held(kind: Kind, text: &str, number: u32) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Page(number)), marked: false }
}

#[test]
fn a_header_and_a_footer_that_run_through_a_document_stand_once_and_first_and_last_on_their_page() {
    let texts = ["amber", "basalt", "cedar"].map(|body| page("Harbor report", body, "Quay office"));
    let expected = ["1 Harbor report", "1 amber", "1 Quay office", "2 basalt", "3 cedar"];
    assert_eq!(said(Vec::new(), &scans(&texts)), expected);
}

#[test]
fn a_header_says_the_same_whatever_its_spacing_its_capitals_and_its_marks_of_a_heading() {
    let texts = [page("# Harbor  report", "amber", ""), page("HARBOR\nreport", "basalt", "")];
    assert_eq!(said(Vec::new(), &scans(&texts)), ["1 Harbor  report", "1 amber", "2 basalt"]);
}

#[test]
fn of_several_headers_only_the_one_that_repeats_is_dropped() {
    let texts = [
        page("Harbor report\n\nTides", "amber", "March\n\nQuay office"),
        page("Harbor report\n\nWinds", "basalt", "April\n\nQuay office"),
    ];
    let expected =
        ["1 Harbor report", "1 Tides", "1 amber", "1 March", "1 Quay office", "2 Winds", "2 basalt", "2 April"];
    assert_eq!(said(Vec::new(), &scans(&texts)), expected);
}

#[test]
fn a_header_with_other_words_or_another_number_stays() {
    let texts = ["12 March", "13 March", "13 March"].map(|day| page(day, "tide", ""));
    assert_eq!(said(Vec::new(), &scans(&texts)), ["1 12 March", "1 tide", "2 13 March", "2 tide", "3 tide"]);
}

#[test]
fn a_header_is_compared_with_the_page_before_alone_and_with_headers_alone() {
    let texts = [page("Tides", "amber", ""), page("Winds", "Tides", "Tides"), page("Tides", "Winds", "")];
    let expected = ["1 Tides", "1 amber", "2 Winds", "2 Tides", "2 Tides", "3 Tides", "3 Winds"];
    assert_eq!(said(Vec::new(), &scans(&texts)), expected);
}

#[test]
fn a_header_stays_where_the_page_before_was_not_read_by_the_model() {
    let text = || page("Harbor report", "amber", "Quay office");
    let pages = FileRead { pages: BTreeMap::from([(1, scan(&text())), (3, scan(&text()))]), ..FileRead::default() };
    let file = vec![held(Kind::Paragraph, "Harbor report", 2)];
    let expected = [
        "1 Harbor report",
        "1 amber",
        "1 Quay office",
        "2 Harbor report",
        "3 Harbor report",
        "3 amber",
        "3 Quay office",
    ];
    assert_eq!(said(file, &pages), expected);
}

#[test]
fn a_page_that_holds_text_keeps_every_word_of_the_file_though_it_repeats_a_header() {
    let pictured =
        |body: &str| PageRead { cause: ReadingCause::Pictured, ..scan(&page("Harbor report", body, "Quay office")) };
    let file = vec![held(Kind::Paragraph, "Harbor report", 1), held(Kind::Paragraph, "Harbor report", 2)];
    let expected = ["1 Harbor report", "1 amber", "1 Quay office", "2 Harbor report", "2 basalt"];
    assert_eq!(said(file, &read(vec![pictured("amber"), pictured("basalt")])), expected);
}

#[test]
fn a_header_of_the_file_meets_the_one_that_repeats_and_not_the_same_words_further_down() {
    let pictured = |text: &str| PageRead { cause: ReadingCause::Pictured, ..scan(text) };
    let file = vec![held(Kind::Paragraph, "Tides", 2), held(Kind::Paragraph, "amber", 2)];
    let first = page("Tides", "basalt", "");
    for second in [page("Tides", "amber\n\nTides", ""), page("Tides", "amber", "Tides")] {
        let read = read(vec![pictured(&first), pictured(&second)]);
        assert_eq!(said(file.clone(), &read), ["1 Tides", "1 basalt", "2 Tides", "2 amber", "2 Tides"]);
    }
}

#[test]
fn a_sign_that_stands_once_too_often_parts_the_words_beside_it() {
    let texts = [format!("a{HEADER_END}b{HEADER_END}c{FOOTER_BEGIN}d{FOOTER_BEGIN}e"), format!("f{FOOTER_BEGIN}g")];
    let expected = ["1 a", "1 b", "1 c", "1 d", "1 e", "2 f", "2 g"];
    assert_eq!(said(Vec::new(), &scans(&texts)), expected);
}

#[test]
fn a_header_that_repeats_stays_away_before_a_paragraph_that_the_file_holds_too() {
    let pictured = |body: &str| PageRead { cause: ReadingCause::Pictured, ..scan(&page("Tides", body, "")) };
    let file = vec![held(Kind::Paragraph, "amber", 2)];
    let read = read(vec![pictured("basalt"), pictured("amber\n\ncedar")]);
    assert_eq!(said(file, &read), ["1 Tides", "1 basalt", "2 amber", "2 cedar"]);
}

#[test]
fn hidden_text_does_not_come_back_where_all_that_was_read_is_a_header_that_repeats() {
    let unseen = |text: &str| PageRead { cause: ReadingCause::Unseen, ..scan(text) };
    let file = vec![held(Kind::Paragraph, "harb0r rep0rt", 1), held(Kind::Paragraph, "harb0r rep0rt", 2)];
    let pages = read(vec![unseen(&page("Harbor report", "", "")), unseen(&page("Harbor report", "", ""))]);
    assert_eq!(said(file, &pages), ["1 Harbor report"]);
}

#[test]
fn a_heading_of_the_outline_takes_the_place_of_the_heading_on_its_page_and_not_of_the_header() {
    let file = vec![held(Kind::Heading(1), "3. The Gate", 1)];
    let read = scans(&[page("# 3 The Gate", "above\n\n# 3 The gate\n\nthe gate is closed", "")]);
    let kinds: Vec<Kind> = woven(file.clone(), &read).iter().map(|piece| piece.kind).collect();
    assert_eq!(said(file, &read), ["1 3 The Gate", "1 above", "1 3. The Gate", "1 the gate is closed"]);
    assert_eq!(kinds, [Kind::Paragraph, Kind::Paragraph, Kind::Heading(1), Kind::Paragraph]);
}

#[test]
fn a_page_cut_before_its_footer_or_in_a_loop_still_tells_its_header() {
    let cut = |end: PageEnd, body: &str| PageRead { end, ..scan(&format!("Harbor report{HEADER_END}{body}")) };
    let looped = "amber\n".repeat(200);
    let pages = vec![cut(PageEnd::InLoop, &looped), cut(PageEnd::AtBound, "basalt"), cut(PageEnd::Whole, "cedar")];
    assert_eq!(said(Vec::new(), &read(pages)), ["1 Harbor report", "1 amber", "2 basalt", "3 cedar"]);
}

#[test]
fn a_footer_that_the_page_before_wrote_in_a_loop_is_the_same_footer() {
    let looped = format!("amber{FOOTER_BEGIN}{}", "Quay office\n".repeat(600));
    let pages = vec![PageRead { end: PageEnd::InLoop, ..scan(&looped) }, scan(&page("", "basalt", "Quay office"))];
    assert_eq!(said(Vec::new(), &read(pages)), ["1 amber", "1 Quay office", "2 basalt"]);
}

#[test]
fn a_page_without_the_signs_is_all_body_and_loses_nothing() {
    let texts = ["Harbor report\n\namber", "Harbor report\n\namber"].map(str::to_owned);
    assert_eq!(said(Vec::new(), &scans(&texts)), ["1 Harbor report", "1 amber", "2 Harbor report", "2 amber"]);
}

#[test]
fn what_was_read_of_a_figure_keeps_its_header_and_footer_as_paragraphs_without_the_signs() {
    let figure = |above| FigureRead { above, end: PageEnd::Whole, text: page("# Tides", "a chart", "source") };
    let read = FileRead { figures: BTreeMap::from([(1, vec![figure(0), figure(1)])]), ..FileRead::default() };
    let file = vec![held(Kind::Paragraph, "amber", 1)];
    let expected = ["1 Tides", "1 a chart", "1 source", "1 amber", "1 Tides", "1 a chart", "1 source"];
    assert_eq!(said(file, &read), expected);
}

fn drawn_part(seeded: &mut Seeded) -> Vec<String> {
    (0..seeded.below(3))
        .map(|_| ["Tides", "Winds", "TIDES", "12"].map(str::to_owned))
        .filter_map(|words| {
            let at = usize::try_from(seeded.below(4)).unwrap_or(0);
            words.into_iter().nth(at)
        })
        .collect()
}

#[test]
fn whatever_headers_pages_bear_no_body_loses_a_word_and_only_what_stood_before_is_dropped() {
    let mut seeded = Seeded::new(282);
    for round in 0..400 {
        let pages: Vec<[Vec<String>; 3]> =
            (0..5).map(|_| [drawn_part(&mut seeded), drawn_part(&mut seeded), drawn_part(&mut seeded)]).collect();
        let texts: Vec<String> = pages
            .iter()
            .map(|parts| {
                let [header, body, footer] = parts.each_ref().map(|part| part.join("\n\n"));
                page(&header, &body, &footer)
            })
            .collect();
        let whole = woven(Vec::new(), &scans(&texts));
        let mut before: Option<&[Vec<String>; 3]> = None;
        let mut expected = Vec::new();
        for (number, parts) in (1_u32..).zip(&pages) {
            let repeated = |part: usize, words: &String| {
                let earlier = before.and_then(|page| page.get(part)).into_iter().flatten();
                part != 1 && earlier.into_iter().any(|told| told.eq_ignore_ascii_case(words))
            };
            for (part, words) in parts.iter().enumerate().flat_map(|(part, all)| all.iter().map(move |one| (part, one)))
            {
                expected.extend((!repeated(part, words)).then(|| format!("{number} {words}")));
            }
            before = Some(parts);
        }
        assert_eq!(said(Vec::new(), &scans(&texts)), expected, "round {round}");
        assert!(whole.iter().all(|piece| !piece.text.contains([HEADER_END, FOOTER_BEGIN])), "round {round}");
    }
}
