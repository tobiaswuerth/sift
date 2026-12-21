use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Files, Tested, convert, document, word};

fn at(page: u32, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Page(page)), marked: false }
}

#[test]
fn office_kinds_read_under_their_extensions() {
    let word = sift_convert::kind("plan.DOCX").map(|kind| (kind.name, kind.version));
    assert_eq!(word, Some(("word".to_owned(), 1)));
    let powerpoint = sift_convert::kind("talk.PPTX").map(|kind| (kind.name, kind.version));
    assert_eq!(powerpoint, Some(("powerpoint".to_owned(), 1)));
    assert_eq!(sift_convert::kind("plan.docx.bak"), None);
}

#[test]
fn word_headings_paragraphs_and_lists_become_placed_blocks() -> Tested<()> {
    let body = concat!(
        "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>Harbor plan</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>First paragraph.</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr>",
        "<w:r><w:t>Collect lanterns</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:outlineLvl w:val=\"1\"/></w:pPr><w:r><w:t>Second heading</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![
        at(1, Kind::Heading(1), "Harbor plan"),
        at(1, Kind::Paragraph, "First paragraph."),
        at(1, Kind::Item, "Collect lanterns"),
        at(1, Kind::Heading(2), "Second heading"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_page_breaks_place_blocks_on_their_page() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t>Page one</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>Split</w:t><w:br w:type=\"page\"/><w:t>continued</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>Rendered</w:t><w:lastRenderedPageBreak/><w:t>later</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>Closing</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![
        at(1, Kind::Paragraph, "Page one"),
        at(1, Kind::Paragraph, "Split"),
        at(2, Kind::Paragraph, "continued"),
        at(2, Kind::Paragraph, "Rendered"),
        at(3, Kind::Paragraph, "later"),
        at(3, Kind::Paragraph, "Closing"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_tables_become_markdown() -> Tested<()> {
    let body = concat!(
        "<w:tbl>",
        "<w:tr><w:tc><w:p><w:r><w:t>Name</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:p><w:r><w:t>Count</w:t></w:r></w:p></w:tc></w:tr>",
        "<w:tr><w:tc><w:p><w:r><w:t>Lanterns</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:p><w:r><w:t>4</w:t></w:r></w:p></w:tc></w:tr>",
        "</w:tbl>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let table = "| Name | Count |\n| --- | --- |\n| Lanterns | 4 |";
    assert_eq!(blocks, vec![at(1, Kind::Table, table)]);
    Ok(())
}

#[test]
fn word_merged_table_cells_become_html() -> Tested<()> {
    let body = concat!(
        "<w:tbl>",
        "<w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr>",
        "<w:p><w:r><w:t>Region</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:tcPr><w:vMerge w:val=\"restart\"/></w:tcPr>",
        "<w:p><w:r><w:t>Harbor</w:t></w:r></w:p></w:tc></w:tr>",
        "<w:tr><w:tc><w:p><w:r><w:t>West</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:p><w:r><w:t>East</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr>",
        "</w:tbl>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let html = concat!(
        "<table>\n",
        "<tr><td colspan=\"2\">Region</td><td rowspan=\"2\">Harbor</td></tr>\n",
        "<tr><td>West</td><td>East</td></tr>\n",
        "</table>"
    );
    assert_eq!(blocks, vec![at(1, Kind::Table, html)]);
    Ok(())
}

#[test]
fn word_tracked_deletions_hidden_text_and_comments_are_left_out() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t xml:space=\"preserve\">Visible </w:t></w:r>",
        "<w:r><w:rPr><w:vanish/></w:rPr><w:t>secret</w:t></w:r>",
        "<w:r><w:t>words</w:t></w:r></w:p>",
        "<w:p><w:r><w:t xml:space=\"preserve\">Kept </w:t></w:r>",
        "<w:del w:id=\"1\" w:author=\"A\"><w:r><w:delText>old</w:delText></w:r></w:del>",
        "<w:r><w:t>text</w:t></w:r></w:p>",
        "<w:p><w:commentRangeStart w:id=\"2\"/><w:r><w:t>Reviewed</w:t></w:r>",
        "<w:commentRangeEnd w:id=\"2\"/><w:r><w:commentReference w:id=\"2\"/></w:r></w:p>",
    );
    let comments = concat!(
        "<w:comments xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
        "<w:comment w:id=\"2\"><w:p><w:r><w:t>Secret comment</w:t></w:r></w:p></w:comment></w:comments>",
    );
    let bytes = Files::new().with("word/document.xml", &document(body)).with("word/comments.xml", comments).zipped()?;
    let blocks = convert("plan.docx", bytes)?;
    let expected = vec![
        at(1, Kind::Paragraph, "Visible words"),
        at(1, Kind::Paragraph, "Kept text"),
        at(1, Kind::Paragraph, "Reviewed"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_pictures_are_named_by_their_alternative_text() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:drawing><wp:docPr id=\"1\" name=\"Picture 1\" descr=\"A harbor chart\"/>",
        "</w:drawing></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "A harbor chart")]);
    Ok(())
}

#[test]
fn word_predefined_entities_are_resolved() -> Tested<()> {
    let body = "<w:p><w:r><w:t>Harbor &amp; lanterns &lt;4&gt;</w:t></w:r></w:p>";
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Harbor & lanterns <4>")]);
    Ok(())
}

#[test]
fn word_file_without_a_document_part_is_refused() -> Tested<()> {
    let bytes = Files::new().with("word/other.xml", "<w:document/>").zipped()?;
    let refusal = convert("plan.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("word/document.xml"), "{refusal}");
    Ok(())
}
