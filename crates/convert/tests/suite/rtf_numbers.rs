use sift_core::text::Kind;

use crate::html_text::{block, prose};
use crate::office::Tested;
use crate::rtf_text::rich;

#[test]
fn numbers_that_the_writer_put_beside_headings_and_entries_are_read() -> Tested<()> {
    let read = rich(concat!(
        r"{\stylesheet{\s1 heading 1;}{\s2 heading 2;}}",
        r"{\listtext\pard\plain\b 7\tab}\pard\ls1\s1 Leases\par",
        r"{\listtext\pard\plain\b 7.3\tab}\pard\ls1\ilvl1\s2 {\b Term}ination\par",
        r"{\pntext\f0 (a)\tab}\pard\ls2 in writing\par\pard Notice\par",
    ))?;
    let expected = [
        block(Kind::Heading(1), "7 Leases"),
        block(Kind::Heading(2), "7.3 Termination"),
        block(Kind::Item, "(a) in writing"),
        prose("Notice"),
    ];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn bullets_are_no_numbers() -> Tested<()> {
    let fonts = r"{\fonttbl{\f0 Calibri;}{\f1 Courier New;}{\f3\fcharset2 Symbol;}{\f4\fcharset2 Wingdings;}}";
    let cases = [
        (r"\f3\'b7", "x"),
        (r"\f1 o", "x"),
        (r"\f4 q", "x"),
        (r"\f4\'a7", "x"),
        (r"\f0 -", "x"),
        (r"\u8226 ?", "x"),
        (r"\f0 o.", "o. x"),
        (r"\f0 A", "A x"),
        (r"\f0 \u1072 ?)", "\u{430}) x"),
        (r"\v 4.\v0", "x"),
        ("", "x"),
    ];
    for (marker, expected) in cases {
        let text = format!("{fonts}{{\\listtext{marker}\\tab}}\\pard\\ls1 x\\par");
        assert_eq!(rich(&text)?, [block(Kind::Item, expected)], "{marker}");
    }
    Ok(())
}

#[test]
fn a_number_belongs_to_the_first_words_of_its_own_paragraph() -> Tested<()> {
    let read = rich(concat!(
        r"{\listtext 1.\tab}\ls1  \par{\listtext 2.\tab}\ls1 x\par y\par",
        r"\pard\intbl {\listtext 3.\tab}a\par{\listtext 4.\tab}b\cell {\listtext 5.\tab}\cell c\cell\row\pard z\par",
    ))?;
    let expected = [
        block(Kind::Item, "2. x"),
        block(Kind::Item, "y"),
        block(Kind::Table, "| 3. a 4. b |  | c |\n| --- | --- | --- |"),
        prose("z"),
    ];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn numbers_in_a_footnote_are_read_and_those_of_a_wrapped_web_page_are_not_told_twice() -> Tested<()> {
    let noted = r"Rent{\footnote {\listtext 1.\tab}first\par{\listtext\u8226 ?\tab}second}\par";
    assert_eq!(rich(noted)?, [prose("Rent"), prose("1. first\nsecond")]);
    let wrapped =
        concat!(r"\ansi\fromhtml1 {\*\htmltag64 <ol><li>}{\listtext 1.\tab}Cast off", r"{\*\htmltag72 </li></ol>}",);
    assert_eq!(rich(wrapped)?, [block(Kind::Item, "1. Cast off")]);
    Ok(())
}

#[test]
fn a_marker_of_any_length_costs_its_paragraph_nothing() -> Tested<()> {
    for (length, expected) in [(64, format!("{} x", "7".repeat(64))), (65, "x".to_owned()), (1 << 20, "x".to_owned())] {
        let text = format!(r"{{\listtext {}\tab}}\pard\ls1 x\par", "7".repeat(length));
        assert_eq!(rich(&text)?, [block(Kind::Item, &expected)], "{length}");
    }
    let split = format!(r"{{\listtext {}\tab}}\pard\ls1 x\par", r"7{\b 7}".repeat(100_000));
    assert_eq!(rich(&split)?, [block(Kind::Item, "x")]);
    Ok(())
}
