use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::prose;
use crate::office::Tested;
use crate::office::convert;
use crate::office::paragraph;
use crate::office::placed;
use crate::office_lost::HIDDEN;
use crate::office_lost::MOST_PARTS;
use crate::office_lost::TOO_MUCH;
use crate::office_lost::named;
use crate::office_lost::read;
use crate::office_lost::rows;
use crate::open_kit::body_of;
use crate::open_kit::words;

fn refusal(body: &str) -> Option<String> {
    read(body).err().map(|fault| fault.to_string())
}

fn own_styles(before: usize) -> Tested<Vec<Piece>> {
    let hidden = |name: &str| named("text", name, "", HIDDEN);
    let styles: String = (0..before).map(|number| hidden(&format!("N{number}"))).chain([hidden("Secret")]).collect();
    let body = words("a<text:span text:style-name=\"Secret\">x</text:span>");
    convert("notes.odt", body_of("text", &styles, &body)?)
}

#[test]
fn a_table_of_as_many_parts_as_are_kept_is_read() -> Tested<()> {
    assert_eq!(rows(MOST_PARTS)?, Vec::new());
    Ok(())
}

#[test]
fn a_table_of_one_part_more_is_refused_before_the_memory_is_used_up() {
    assert_eq!(rows(MOST_PARTS + 1).err().map(|fault| fault.to_string()), Some(TOO_MUCH.to_owned()));
}

#[test]
fn the_parts_of_one_table_do_not_count_for_the_next() -> Tested<()> {
    let table = format!("<w:tbl>{}</w:tbl>", "<w:tr/>".repeat(MOST_PARTS / 2 + 1));
    assert_eq!(read(&format!("{table}{table}{}", paragraph("a")))?, [placed(1, Kind::Paragraph, "a")]);
    Ok(())
}

#[test]
fn the_empty_cells_of_a_row_count_among_its_parts() {
    let row = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", "<w:tc/>".repeat(MOST_PARTS));
    assert_eq!(refusal(&row).as_deref(), Some(TOO_MUCH));
}

#[test]
fn the_paragraphs_of_a_cell_count_only_until_the_cell_is_read() -> Tested<()> {
    let cell = format!("<w:tc>{}</w:tc>", "<w:p/>".repeat(1 << 16));
    assert_eq!(read(&format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cell.repeat(9)))?, Vec::new());
    Ok(())
}

#[test]
fn the_pictures_of_one_paragraph_count_too() {
    let drawing = "xmlns:d=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"";
    let pictures = format!("<w:p><w:r {drawing}>{}</w:r></w:p>", "<d:docPr title=\"a\"/>".repeat(MOST_PARTS + 1));
    assert_eq!(refusal(&pictures).as_deref(), Some(TOO_MUCH));
}

#[test]
fn the_page_breaks_of_one_paragraph_count_too() {
    let pages = format!("<w:p><w:r>{}</w:r></w:p>", "<w:br w:type=\"page\"/>".repeat(MOST_PARTS + 1));
    assert_eq!(refusal(&pages).as_deref(), Some(TOO_MUCH));
}

#[test]
fn the_own_styles_of_an_open_document_are_read_up_to_their_bound() -> Tested<()> {
    assert_eq!([own_styles((1 << 16) - 1)?, own_styles(1 << 16)?], [[prose("a")], [prose("ax")]]);
    Ok(())
}
