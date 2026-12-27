use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, prose};
use crate::office::{Files, Tested, convert};
use crate::open_kit::{body_of, boxed, content, grid, line, refusal_of, veil, words};

const MOST_PIECES: usize = 1 << 18;
const HEADED: &str = concat!(
    "<style:master-page style:name=\"MP0\" style:page-layout-name=\"PL0\"><style:header>",
    "<text:p text:style-name=\"Header\">Northvale Harbor Office</text:p></style:header><style:footer>",
    "<text:p text:style-name=\"Footer\">Ref. NH-204, page<text:s/>",
    "<text:page-number text:fixed=\"false\">1</text:page-number></text:p></style:footer></style:master-page>",
);

pub(crate) fn body(kind: &str, inner: &str) -> String {
    content("", &format!("<office:{kind}>{inner}</office:{kind}>"))
}

pub(crate) fn styled(automatic: &str, pages: &str) -> String {
    let opened = content(automatic, "").replace("document-content", "document-styles");
    opened.replace("<office:body></office:body>", &format!("<office:master-styles>{pages}</office:master-styles>"))
}

fn paged(pages: &str) -> Tested<Vec<Piece>> {
    let text = body("text", &words("The harbor opens at dawn."));
    convert("letter.odt", Files::new().with("content.xml", &text).with("styles.xml", &styled("", pages)).zipped()?)
}

pub(crate) fn flat(pages: &str, kind: &str, inner: &str) -> String {
    let opened = body(kind, inner).replace("document-content", "document");
    opened.replace("<office:body>", &format!("<office:master-styles>{pages}</office:master-styles><office:body>"))
}

pub(crate) fn page(name: &str, inner: &str) -> String {
    format!("<style:master-page style:name=\"{name}\">{inner}</style:master-page>")
}

#[test]
fn a_text_gives_its_header_first_and_its_footer_last_without_the_page_number() -> Tested<()> {
    let expected = [prose("Northvale Harbor Office"), prose("The harbor opens at dawn."), prose("Ref. NH-204, page")];
    assert_eq!(paged(HEADED)?, expected);
    Ok(())
}

#[test]
fn a_header_that_every_kind_of_page_repeats_is_told_once_and_another_one_too() -> Tested<()> {
    let same = "<style:header><text:p>Harbor</text:p></style:header>";
    let left = "<style:header-left><text:p>Harbor </text:p></style:header-left>";
    let first = "<style:header-first><text:p>Welcome</text:p></style:header-first>";
    let foot = "<style:footer-first><text:p>Harbor</text:p></style:footer-first>";
    let pages = [page("A", &[same, left, first, foot].concat()), page("B", same)].concat();
    let expected = [prose("Harbor"), prose("Welcome"), prose("The harbor opens at dawn."), prose("Harbor")];
    assert_eq!(paged(&pages)?, expected);
    Ok(())
}

#[test]
fn a_header_that_is_switched_off_or_holds_no_words_gives_nothing() -> Tested<()> {
    let off = "<style:header style:display=\"false\"><text:p>Old name</text:p></style:header>";
    let empty = "<style:footer><text:p/></style:footer><style:other><text:p>none</text:p></style:other>";
    assert_eq!(paged(&page("A", &[off, empty].concat()))?, [prose("The harbor opens at dawn.")]);
    Ok(())
}

#[test]
fn a_style_hides_only_in_the_part_that_declares_it() -> Tested<()> {
    let hidden = veil("paragraph", "P1", "text-properties text:display=\"none\"");
    let line = "<text:p text:style-name=\"P1\">Told</text:p>";
    let header = page("A", &format!("<style:header>{line}</style:header>"));
    let text = content(&hidden, &format!("<office:text>{line}{}</office:text>", words("Shown")));
    let here = Files::new().with("content.xml", &text).with("styles.xml", &styled("", &header)).zipped()?;
    assert_eq!(convert("letter.odt", here)?, [prose("Told"), prose("Shown")]);
    let bare = body("text", line);
    let there = Files::new().with("content.xml", &bare).with("styles.xml", &styled(&hidden, &header)).zipped()?;
    assert_eq!(convert("letter.odt", there)?, [prose("Told")]);
    Ok(())
}

#[test]
fn the_furniture_of_a_sheet_and_of_a_deck_is_left_out() -> Tested<()> {
    let sheet = grid("Berths", &[line(&boxed("Boat")), line(&boxed("Heron"))].concat());
    let deck = format!("<draw:page><draw:frame>{}</draw:frame></draw:page>", words("Tides"));
    for (kind, inner, name) in [("spreadsheet", sheet, "a.ods"), ("presentation", deck, "a.odp")] {
        let xml = body(kind, &inner);
        let alone = convert(name, Files::new().with("content.xml", &xml).zipped()?)?;
        let beside = Files::new().with("content.xml", &xml).with("styles.xml", &styled("", HEADED)).zipped()?;
        assert_eq!(convert(name, beside)?, alone, "{name}");
        assert_eq!(convert(&name.replace(".o", ".fo"), flat(HEADED, kind, &inner).into_bytes())?, alone, "flat {name}");
    }
    Ok(())
}

#[test]
fn a_text_whose_styles_are_damaged_is_read_with_a_note() -> Tested<()> {
    let text = body("text", &words("The harbor opens at dawn."));
    let read =
        convert("letter.odt", Files::new().with("content.xml", &text).with("styles.xml", "<a><b></a>").zipped()?)?;
    let said: Vec<&str> = read.iter().map(|piece| piece.text.as_str()).collect();
    assert_eq!(said.first(), Some(&"The harbor opens at dawn."));
    let noted =
        said.last().is_some_and(|last| last.starts_with("The headers and footers of this file could not be read: "));
    assert_eq!((said.len(), noted), (3, true));
    Ok(())
}

#[test]
fn a_file_whose_styles_are_damaged_says_that_hidden_words_may_be_shown() -> Tested<()> {
    let table = grid("Berths", &line(&boxed("Boat")));
    let slide = format!("<draw:page><draw:frame>{}</draw:frame></draw:page>", words("Boat"));
    for (kind, inner, name) in
        [("text", words("Boat"), "a.odt"), ("spreadsheet", table, "a.ods"), ("presentation", slide, "a.odp")]
    {
        let text = body(kind, &inner);
        let read = convert(name, Files::new().with("content.xml", &text).with("styles.xml", "<a><b></a>").zipped()?)?;
        let note = "The styles of this file could not be read, so words that a style hides may be shown: ";
        assert_eq!(read.iter().filter(|piece| piece.text.starts_with(note)).count(), 1, "{name}");
        assert!(read.iter().any(|piece| piece.text.contains("Boat")), "{name}");
    }
    Ok(())
}

#[test]
fn the_flat_forms_are_read_like_the_packed_ones() -> Tested<()> {
    let table = grid("Berths", &[line(&boxed("Boat")), line(&boxed("Heron"))].concat());
    let slide = format!("<draw:page><draw:frame>{}</draw:frame></draw:page>", words("Tides"));
    let cases = [("text", words("Dawn."), "odt"), ("spreadsheet", table, "ods"), ("presentation", slide, "odp")];
    for (kind, inner, packed) in cases {
        let expected = convert(&format!("a.{packed}"), body_of(kind, "", &inner)?)?;
        let xml = flat("", kind, &inner);
        let marked = format!("\u{feff}{xml}");
        assert_eq!(convert(&format!("a.f{packed}"), xml.into_bytes())?, expected, "{kind}");
        assert_eq!(convert(&format!("a.f{packed}"), marked.into_bytes())?, expected, "{kind}");
    }
    Ok(())
}

#[test]
fn a_flat_text_gives_its_header_and_footer_and_leaves_the_bytes_of_a_picture_out() -> Tested<()> {
    let picture = "<text:p><draw:frame><draw:image><office:binary-data>iVBORw0K</office:binary-data></draw:image></draw:frame>Dawn.</text:p>";
    let read = convert("letter.fodt", flat(HEADED, "text", picture).into_bytes())?;
    assert_eq!(read, [prose("Northvale Harbor Office"), prose("Dawn."), prose("Ref. NH-204, page")]);
    Ok(())
}

#[test]
fn xml_that_is_no_flat_document_is_refused() -> Tested<()> {
    let refused = "is not an OpenDocument file: its XML holds no office:document";
    assert_eq!(refusal_of("a.fodt", b"<html><p>Dawn.</p></html>".to_vec())?, refused);
    assert_eq!(refusal_of("a.fodt", body("text", &words("Dawn.")).into_bytes())?, refused);
    Ok(())
}

#[test]
fn a_heading_in_a_header_keeps_its_kind() -> Tested<()> {
    let header = "<style:header><text:h text:outline-level=\"2\">Harbor</text:h></style:header>";
    let expected = [block(Kind::Heading(2), "Harbor"), prose("The harbor opens at dawn.")];
    assert_eq!(paged(&page("A", header))?, expected);
    Ok(())
}

#[test]
fn what_stands_beside_the_kinds_of_page_gives_no_header() -> Tested<()> {
    let header = |name: &str| format!("<style:header><text:p>{name}</text:p></style:header>");
    let beside = format!("<style:handout-master>{}</style:handout-master>", header("Handout"));
    let pages = [beside, page("A", &header("Harbor")), header("Loose")].concat();
    assert_eq!(paged(&pages)?, [prose("Harbor"), prose("The harbor opens at dawn.")]);
    Ok(())
}

fn headed_paragraphs(count: usize) -> Vec<u8> {
    let header = page("A", "<style:header><text:p>Harbor</text:p></style:header>");
    flat(&header, "text", &"<text:p>a</text:p>".repeat(count)).into_bytes()
}

#[test]
fn a_header_and_paragraphs_that_together_are_as_many_blocks_as_a_file_may_give_are_read() -> Tested<()> {
    assert_eq!(convert("letter.fodt", headed_paragraphs(MOST_PIECES.saturating_sub(1)))?.len(), MOST_PIECES);
    Ok(())
}

#[test]
fn a_header_counts_among_the_blocks_a_file_may_give() -> Tested<()> {
    let refusal = refusal_of("letter.fodt", headed_paragraphs(MOST_PIECES))?;
    assert_eq!(refusal, "the file holds more blocks than the converter returns");
    Ok(())
}

#[test]
fn a_picture_in_a_header_says_nothing_as_in_word_and_rich_text() -> Tested<()> {
    let logo = "<draw:frame><draw:image/><svg:desc>The lantern of the harbor office</svg:desc></draw:frame>";
    let header = format!("<style:header><text:p>Harbor{logo}</text:p>{logo}</style:header>");
    let expected = ["Harbor", "The harbor opens at dawn."].map(prose);
    assert_eq!(paged(&page("A", &header))?, expected);
    Ok(())
}
