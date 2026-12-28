use sift_core::text::Kind;
use sift_proto::converting::Sent;
use sift_proto::readout::Body;
use sift_testkit::seeded::Seeded;

use crate::office::{Tested, joined};
use crate::pdf_kit::{read_pdf, stream, with_content};

const ROUNDS: usize = 24;
const WORDS: [&str; 7] = ["harbor", "Tide.", "pier,", "lantern", "Moor", "gulls:", "low-"];
const SMALL: u16 = 1;
const USUAL: u16 = 12;

#[derive(Clone)]
struct Set {
    left: u16,
    height: u16,
    text: String,
}

fn set(left: u16, height: u16, text: &str) -> Set {
    Set { left, height, text: text.to_owned() }
}

fn printed(size: u16, lines: &[Set]) -> Vec<u8> {
    let shown = joined(lines, |Set { left, height, text }| format!("1 0 0 1 {left} {height} Tm ({text}) Tj "));
    with_content(stream("", format!("BT /F1 {size} Tf {shown}ET").as_bytes()))
}

fn paragraphs(lines: &[Set]) -> Tested<Vec<String>> {
    paragraphs_at(USUAL, lines)
}

fn paragraphs_at(size: u16, lines: &[Set]) -> Tested<Vec<String>> {
    let read = read_pdf("plan.pdf", Sent::Bytes(printed(size, lines)))?.into_iter().next().ok_or("a document")?;
    let Body::Blocks(pieces) = read.body else { return Err("a body of blocks".into()) };
    assert!(pieces.iter().all(|piece| piece.kind == Kind::Paragraph));
    Ok(pieces.into_iter().map(|piece| piece.text).collect())
}

#[test]
fn a_wider_gap_between_two_lines_begins_a_paragraph() -> Tested<()> {
    let lines = [
        set(72, 700, "The harbor opens at"),
        set(72, 686, "dawn."),
        set(72, 664, "Boats leave with"),
        set(72, 650, "the tide."),
    ];
    assert_eq!(paragraphs(&lines)?, ["The harbor opens at\ndawn.", "Boats leave with\nthe tide."]);
    Ok(())
}

#[test]
fn lines_set_at_one_distance_stay_one_paragraph_however_wide_it_is() -> Tested<()> {
    for pitch in [14, 28, 60] {
        let lines: Vec<Set> =
            (0..5_u16).map(|row| set(72, 700_u16.saturating_sub(row.saturating_mul(pitch)), "One row")).collect();
        assert_eq!(paragraphs(&lines)?, [["One row"; 5].join("\n")], "{pitch}");
    }
    Ok(())
}

#[test]
fn a_distance_a_little_above_the_usual_begins_no_paragraph() -> Tested<()> {
    let lines = [set(72, 700, "One"), set(72, 686, "two"), set(72, 669, "three"), set(72, 655, "four")];
    assert_eq!(paragraphs(&lines)?, ["One\ntwo\nthree\nfour"]);
    Ok(())
}

#[test]
fn an_indented_first_line_after_a_finished_sentence_begins_a_paragraph() -> Tested<()> {
    let lines = [
        set(90, 700, "The harbor opens at"),
        set(72, 686, "dawn."),
        set(90, 672, "Boats leave with"),
        set(72, 658, "the tide."),
        set(90, 644, "Gulls follow"),
        set(72, 630, "them out."),
    ];
    let expected = ["The harbor opens at\ndawn.", "Boats leave with\nthe tide.", "Gulls follow\nthem out."];
    assert_eq!(paragraphs(&lines)?, expected);
    Ok(())
}

#[test]
fn an_indented_line_that_goes_on_with_a_sentence_begins_no_paragraph() -> Tested<()> {
    let lines = [
        set(72, 700, "Quill, M. A history of"),
        set(90, 686, "small harbors, Northvale"),
        set(72, 672, "Reed, T. Tides and the"),
        set(90, 658, "piers of the coast."),
    ];
    assert_eq!(paragraphs(&lines)?.len(), 1);
    Ok(())
}

#[test]
fn a_line_far_to_the_right_or_one_whose_next_does_not_return_is_no_first_line() -> Tested<()> {
    let far = [set(72, 700, "Opening hours."), set(300, 686, "Dawn"), set(72, 672, "Closing hours.")];
    let moved = [set(72, 700, "Opening hours."), set(90, 686, "Dawn"), set(90, 672, "Dusk")];
    let last = [set(72, 700, "Opening hours."), set(90, 686, "Dawn")];
    assert_eq!([paragraphs(&far)?.len(), paragraphs(&moved)?.len(), paragraphs(&last)?.len()], [1, 1, 1]);
    Ok(())
}

#[test]
fn a_new_column_and_words_of_one_line_set_apart_begin_no_paragraph() -> Tested<()> {
    let columns = [
        set(72, 700, "The harbor opens"),
        set(72, 686, "at dawn and the"),
        set(320, 700, "boats leave with"),
        set(320, 686, "the tide."),
    ];
    assert_eq!(paragraphs(&columns)?, ["The harbor opens\nat dawn and the\nboats leave with\nthe tide."]);
    let apart = [set(72, 700, "Pier"), set(300, 700, "Nine"), set(72, 686, "Quay"), set(300, 686, "Ten")];
    assert_eq!(paragraphs(&apart)?.len(), 1);
    Ok(())
}

fn scattered(random: &mut Seeded) -> Vec<Set> {
    let mut draw = |below: u64| u16::try_from(random.below(below)).unwrap_or_default();
    let count = draw(20).saturating_add(1);
    let mut height = 760_u16;
    (0..count)
        .map(|_| {
            height = height.saturating_sub(draw(20).saturating_add(13));
            let words: Vec<&str> = (0..=draw(4)).filter_map(|_| WORDS.get(usize::from(draw(7))).copied()).collect();
            set(draw(200).saturating_add(40), height, &words.join(" "))
        })
        .collect()
}

#[test]
fn wherever_lines_stand_each_is_kept_whole_and_in_its_order_and_none_is_parted_from_its_hyphen() -> Tested<()> {
    let mut random = Seeded::new(0x51f7);
    for round in 0..ROUNDS {
        let lines = scattered(&mut random);
        let written: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        let read = paragraphs(&lines)?;
        assert_eq!(read.iter().flat_map(|text| text.lines()).collect::<Vec<_>>(), written, "{round}");
        let parted = read.iter().rev().skip(1).filter(|text| text.ends_with('-')).count();
        assert_eq!(parted, 0, "{round}");
    }
    Ok(())
}

fn rows(top: u16, pitch: u16, count: u16, text: &str) -> Vec<Set> {
    (0..count).map(|row| set(72, top.saturating_sub(row.saturating_mul(pitch)), text)).collect()
}

fn block(text: &str, rows: usize) -> String {
    vec![text; rows].join("\n")
}

#[test]
fn text_above_closer_set_notes_stays_whole_and_the_notes_too() -> Tested<()> {
    for gap in [12_u16, 24] {
        let notes = rows(640_u16.saturating_sub(gap), 9, 12, "A note");
        let lines = [rows(760, 12, 11, "A row of text"), notes].concat();
        assert_eq!(paragraphs(&lines)?, [block("A row of text", 11), block("A note", 12)], "{gap}");
    }
    Ok(())
}

#[test]
fn a_word_parted_by_a_hyphen_is_not_parted_by_a_wider_gap() -> Tested<()> {
    let lines = [
        set(72, 700, "The harbor opens at the har-"),
        set(72, 672, "bor bell."),
        set(72, 658, "Boats leave with"),
        set(72, 644, "the tide."),
    ];
    assert_eq!(paragraphs(&lines)?, ["The harbor opens at the har-\nbor bell.\nBoats leave with\nthe tide."]);
    Ok(())
}

#[test]
fn a_single_line_set_apart_is_a_paragraph_and_a_low_sign_beside_a_line_begins_none() -> Tested<()> {
    let apart = [rows(700, 14, 3, "Text"), rows(644, 28, 1, "Alone"), rows(616, 14, 3, "Text")].concat();
    assert_eq!(paragraphs(&apart)?, [block("Text", 3), "Alone".into(), block("Text", 3)]);
    let low = [rows(700, 14, 4, "Text"), vec![set(200, 654, "n")], rows(644, 14, 4, "Text")].concat();
    assert_eq!(paragraphs(&low)?.len(), 1);
    Ok(())
}

#[test]
fn a_page_of_more_than_64_kib_is_kept_in_one_piece() -> Tested<()> {
    let row = "i".repeat(2_000);
    let page = |count: u16| [rows(780, 10, count, &row), rows(400, 10, count, &row)].concat();
    let small = paragraphs_at(SMALL, &page(16))?;
    let large = paragraphs_at(SMALL, &page(17))?;
    assert_eq!([small, large], [vec![block(&row, 16); 2], vec![block(&row, 34)]]);
    Ok(())
}
