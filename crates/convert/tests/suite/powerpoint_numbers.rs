use sift_core::text::Kind;

use crate::office::{Tested, convert, deck, joined, noted, shown};
use crate::powerpoint::table;

fn entry(level: u32, bullet: &str, text: &str) -> String {
    format!("<a:p><a:pPr lvl=\"{level}\">{bullet}</a:pPr><a:r><a:t>{text}</a:t></a:r></a:p>")
}

fn counted(kind: &str) -> String {
    format!("<a:buAutoNum type=\"{kind}\"/>")
}

fn shape(lines: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Body\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
         <p:txBody>{lines}</p:txBody></p:sp>"
    )
}

fn told(body: &str) -> Tested<Vec<String>> {
    Ok(convert("talk.pptx", deck(&[shown(body)])?)?.into_iter().map(|piece| piece.text).collect())
}

#[test]
fn powerpoint_numbered_lines_carry_their_numbers_and_stay_entries() -> Tested<()> {
    let lines = joined(["Cast off", "Haul in", "Set course"], |text| entry(0, &counted("arabicPeriod"), text));
    let read = convert("talk.pptx", deck(&[shown(&shape(&lines))])?)?;
    let said: Vec<_> = read.iter().map(|piece| (piece.kind, piece.text.as_str())).collect();
    assert_eq!(said, [(Kind::Item, "1. Cast off"), (Kind::Item, "2. Haul in"), (Kind::Item, "3. Set course")]);
    Ok(())
}

#[test]
fn powerpoint_each_scheme_of_numbers_is_written_as_it_is_shown() -> Tested<()> {
    let cases = [
        ("arabicPeriod", "28."),
        ("arabicParenR", "28)"),
        ("arabicParenBoth", "(28)"),
        ("arabicPlain", "28"),
        ("alphaLcPeriod", "ab."),
        ("alphaUcParenR", "AB)"),
        ("romanLcParenBoth", "(xxviii)"),
        ("romanUcPeriod", "XXVIII."),
        ("circleNumDbPlain", "28"),
        ("", "28"),
    ];
    for (kind, label) in cases {
        let bullet = format!("<a:buAutoNum type=\"{kind}\" startAt=\"28\"/>");
        assert_eq!(told(&shape(&entry(0, &bullet, "x")))?, [format!("{label} x")], "{kind}");
    }
    Ok(())
}

#[test]
fn powerpoint_a_count_goes_on_over_deeper_lines_and_begins_anew_behind_others() -> Tested<()> {
    let (figure, letter) = (counted("arabicPeriod"), counted("alphaLcPeriod"));
    let lines = [
        entry(0, &figure, "a"),
        entry(1, &letter, "b"),
        entry(1, &letter, "c"),
        entry(0, &figure, "d"),
        entry(1, &letter, "e"),
        entry(0, &figure, " "),
        entry(0, &figure, "f"),
        entry(0, "<a:buNone/>", "g"),
        entry(0, &figure, "h"),
        entry(0, "", " "),
        entry(0, &figure, "h"),
        entry(0, &letter, "i"),
        entry(0, "<a:buAutoNum type=\"alphaLcPeriod\" startAt=\"5\"/>", "j"),
        entry(0, "<a:buAutoNum type=\"alphaLcPeriod\" startAt=\"5\"/>", "k"),
    ];
    let expected = ["1. a", "a. b", "b. c", "2. d", "a. e", "3. f", "g", "1. h", "1. h", "a. i", "e. j", "f. k"]
        .map(str::to_owned);
    assert_eq!(told(&shape(&lines.concat()))?, expected);
    Ok(())
}

#[test]
fn powerpoint_each_shape_cell_and_note_counts_for_itself() -> Tested<()> {
    let line = entry(0, &counted("arabicPeriod"), "x");
    let cell = format!("<a:tc><a:txBody>{line}{line}</a:txBody></a:tc>");
    let body = [shape(&line), shape(&line), table(&format!("<a:tr>{cell}{cell}</a:tr>"))].concat();
    let read = convert("talk.pptx", deck(&[noted(&body, &shape(&line))])?)?;
    let said: Vec<_> = read.iter().map(|piece| piece.text.as_str()).collect();
    assert_eq!(said, ["1. x", "1. x", "| 1. x 2. x | 1. x 2. x |\n| --- | --- |", "Notes: 1. x"]);
    Ok(())
}

#[test]
fn powerpoint_levels_and_starts_out_of_reach_are_answered() -> Tested<()> {
    let odd = |level: &str, start: &str| {
        let bullet = format!("<a:buAutoNum type=\"arabicPeriod\" startAt=\"{start}\"/>");
        entry(0, &bullet, "x").replace("lvl=\"0\"", &format!("lvl=\"{level}\"")).repeat(2)
    };
    for (level, start, expected) in [
        ("99", "1", ["1. x", "2. x"]),
        ("-1", "1", ["1. x", "2. x"]),
        ("0", "none", ["1. x", "2. x"]),
        ("0", "0", ["0. x", "1. x"]),
        ("0", "4294967295", ["4294967295. x", "4294967295. x"]),
    ] {
        assert_eq!(told(&shape(&odd(level, start)))?, expected, "{level} {start}");
    }
    Ok(())
}
