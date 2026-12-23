use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, prose};
use crate::office::{Tested, convert, joined, word};
use crate::open_kit::{grid, line, slideshow, spreadsheet, text_document};

struct Shown {
    before: &'static str,
    picture: &'static str,
    after: &'static str,
}

const INSIDE: Shown = Shown { before: "Berths ", picture: "A blue pier", after: "beside the words." };
const AT_THE_START: Shown = Shown { before: "", picture: "A floating pier", after: "Ledger of berths." };
const AT_THE_END: Shown = Shown { before: "The harbor at night.", picture: "A lantern", after: "" };
const ALONE: Shown = Shown { before: "", picture: "A chart of depths", after: "" };
const UNDESCRIBED: Shown = Shown { before: "No words ", picture: " ", after: "for this one." };
const OPEN: Shown = Shown { before: "open", picture: "", after: "" };

fn drawn(label: &str, inner: &str) -> String {
    format!(
        "<w:r><w:drawing><wp:anchor><wp:docPr id=\"1\" name=\"Picture 1\" {label}/>{inner}</wp:anchor></w:drawing></w:r>"
    )
}

fn in_word(shown: &Shown) -> String {
    let run = |text: &str| format!("<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r>");
    let picture = drawn(&format!("descr=\"{}\"", shown.picture), "");
    format!("<w:p>{}{picture}{}</w:p>", run(shown.before), run(shown.after))
}

fn framed(inner: &str) -> String {
    format!("<draw:frame draw:name=\"Picture 1\">{inner}</draw:frame>")
}

fn pictured(description: &str) -> String {
    framed(&format!("<draw:image/><svg:title/><svg:desc>{description}</svg:desc>"))
}

fn in_open_text(shown: &Shown) -> String {
    format!("<text:p>{}{}{}</text:p>", shown.before, pictured(shown.picture), shown.after)
}

fn in_rich_text(shown: &Shown) -> String {
    let told = |name: &str, value: &str| format!("{{\\sp{{\\sn {name}}}{{\\sv {value}}}}}");
    let label = [told("wzName", "Picture 1"), told("wzDescription", shown.picture)].concat();
    format!("{}{{\\*\\shppict{{\\pict{{\\*\\picprop{label}}}\\pngblip 89504e47}}}}{}", shown.before, shown.after)
}

fn from_word(body: &str) -> Tested<Vec<Piece>> {
    let read = convert("harbor.docx", word(body)?)?;
    Ok(read.into_iter().map(|piece| Piece { place: None, ..piece }).collect())
}

fn from_rich_text(body: &str) -> Tested<Vec<Piece>> {
    convert("harbor.rtf", format!("{{\\rtf1\\ansi {body}}}").into_bytes())
}

fn on_a_slide(kind: Kind, text: &str) -> Piece {
    Piece { place: Some(Place::Slide(1)), ..block(kind, text) }
}

#[test]
fn what_a_picture_says_is_a_paragraph_after_its_own_in_word_open_document_and_rich_text_alike() -> Tested<()> {
    let shown = [INSIDE, AT_THE_START, AT_THE_END, ALONE, UNDESCRIBED];
    let expected = [
        "Berths beside the words.",
        "A blue pier",
        "Ledger of berths.",
        "A floating pier",
        "The harbor at night.",
        "A lantern",
        "A chart of depths",
        "No words for this one.",
    ]
    .map(prose);
    assert_eq!(from_word(&joined(&shown, in_word))?, expected);
    assert_eq!(text_document("", &joined(&shown, in_open_text))?, expected);
    assert_eq!(from_rich_text(&joined(&shown, |line| in_rich_text(line) + "\\par "))?, expected);
    Ok(())
}

#[test]
fn what_a_picture_in_a_table_says_stands_at_the_end_of_its_cell_in_all_three_formats() -> Tested<()> {
    let rows = [[AT_THE_START, INSIDE], [ALONE, OPEN]];
    let markdown = "| Ledger of berths. A floating pier | Berths beside the words. A blue pier |\n| --- | --- |\n\
                    | A chart of depths | open |";
    let expected = [block(Kind::Table, markdown)];
    let cells = |row: &[Shown; 2]| joined(row, |cell| format!("<w:tc>{}</w:tc>", in_word(cell)));
    let table = joined(&rows, |row| format!("<w:tr>{}</w:tr>", cells(row)));
    assert_eq!(from_word(&format!("<w:tbl>{table}</w:tbl>"))?, expected);
    let cell = |shown: &Shown| format!("<table:table-cell>{}</table:table-cell>", in_open_text(shown));
    assert_eq!(text_document("", &grid("T", &joined(&rows, |row| line(&joined(row, cell)))))?, expected);
    let rich_row = |row: &[Shown; 2]| joined(row, |shown| format!("\\intbl {}\\cell ", in_rich_text(shown)));
    let rich = joined(&rows, |row| format!("\\trowd\\cellx4000\\cellx8000 {}\\row ", rich_row(row)));
    assert_eq!(from_rich_text(&format!("{rich}\\pard"))?, expected);
    Ok(())
}

#[test]
fn what_a_text_box_says_about_itself_stands_before_its_text_in_all_three_formats() -> Tested<()> {
    let expected = ["Berths.", "A warning sign", "Mind the gap"].map(prose);
    let inside = "<w:txbxContent><w:p><w:r><w:t>Mind the gap</w:t></w:r></w:p></w:txbxContent>";
    let boxed = drawn("descr=\"A warning sign\"", inside);
    assert_eq!(from_word(&format!("<w:p><w:r><w:t>Berths.</w:t></w:r>{boxed}</w:p>"))?, expected);
    let frame =
        framed("<draw:text-box><text:p>Mind the gap</text:p></draw:text-box><svg:desc>A warning sign</svg:desc>");
    assert_eq!(text_document("", &format!("<text:p>Berths.{frame}</text:p>"))?, expected);
    let label = "{\\sp{\\sn wzDescription}{\\sv A warning sign}}";
    let rich = format!("Berths.{{\\shp{{\\*\\shpinst{label}{{\\shptxt Mind the gap\\par}}}}}}\\par");
    assert_eq!(from_rich_text(&rich)?, expected);
    Ok(())
}

#[test]
fn open_document_tells_the_description_of_a_picture_or_else_its_title() -> Tested<()> {
    let labels = [
        "<svg:title>Logo</svg:title><svg:desc>A drawn lantern</svg:desc>",
        "<svg:desc>A drawn pier</svg:desc><svg:title>Logo</svg:title>",
        "<svg:title> A chart </svg:title><svg:desc> </svg:desc>",
        "<draw:image-map><draw:area-circle><svg:title>Gate</svg:title></draw:area-circle></draw:image-map>\
         <svg:title>A map</svg:title>",
        "<svg:title/>",
    ];
    let body = joined(labels, |label| format!("<text:p>Berths.{}</text:p>", framed(label)));
    let expected =
        ["Berths.", "A drawn lantern", "Berths.", "A drawn pier", "Berths.", "A chart", "Berths.", "A map", "Berths."];
    assert_eq!(text_document("", &body)?, expected.map(prose));
    Ok(())
}

#[test]
fn a_group_of_pictures_in_a_text_is_told_before_its_pictures_and_a_floating_one_where_it_stands() -> Tested<()> {
    let group = format!("<draw:g>{}{}<svg:title>Both piers</svg:title></draw:g>", pictured("One"), pictured("Two"));
    let expected = ["Berths.", "Both piers", "One", "Two"].map(prose);
    assert_eq!(text_document("", &format!("<text:p>Berths.{group}</text:p>"))?, expected);
    let floating = format!("{}<text:p>Berths.</text:p>", pictured("A lantern"));
    assert_eq!(text_document("", &floating)?, ["A lantern", "Berths."].map(prose));
    Ok(())
}

#[test]
fn a_picture_of_a_slide_is_told_as_a_paragraph_and_one_of_its_notes_is_not() -> Tested<()> {
    let title = "<draw:frame presentation:class=\"title\"><draw:text-box><text:p>Harbor</text:p></draw:text-box>\
                 <svg:title>A signpost</svg:title></draw:frame>";
    let group = format!("<draw:g>{}<svg:desc>Both piers</svg:desc></draw:g>", pictured("A lantern"));
    let notes = format!(
        "<presentation:notes>{}<draw:frame presentation:class=\"notes\"><draw:text-box><text:p>Ring twice</text:p>\
         </draw:text-box></draw:frame></presentation:notes>",
        pictured("A bell")
    );
    let expected = [
        on_a_slide(Kind::Heading(1), "Harbor"),
        on_a_slide(Kind::Paragraph, "A signpost"),
        on_a_slide(Kind::Paragraph, "A lantern"),
        on_a_slide(Kind::Paragraph, "Both piers"),
        on_a_slide(Kind::Paragraph, "Notes: Ring twice"),
    ];
    assert_eq!(slideshow("", &format!("<draw:page>{title}{group}{notes}</draw:page>"))?, expected);
    Ok(())
}

#[test]
fn a_picture_in_a_cell_of_a_sheet_says_nothing_as_in_excel() -> Tested<()> {
    let cell = format!("<table:table-cell><text:p>42</text:p>{}</table:table-cell>", pictured("A lantern"));
    let plain = "<table:table-cell><text:p>42</text:p></table:table-cell>";
    let read = spreadsheet("", &grid("Berths", &line(&cell)))?;
    assert_eq!(read.len(), 1);
    assert_eq!(read, spreadsheet("", &grid("Berths", &line(plain)))?);
    Ok(())
}
