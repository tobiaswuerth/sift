use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Slide, Tested, convert, deck, noted, shown};

pub(crate) const TITLE: &str = concat!(
    "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr>",
    "<p:txBody><a:p><a:r><a:t>Harbor plan</a:t></a:r></a:p></p:txBody></p:sp>",
);
pub(crate) const PARAGRAPH: &str = concat!(
    "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Body\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\"/></p:nvPr></p:nvSpPr>",
    "<p:txBody><a:p><a:r><a:t>First slide paragraph</a:t></a:r></a:p>",
    "<a:p><a:pPr><a:buChar char=\"-\"/></a:pPr><a:r><a:t>Collect lanterns</a:t></a:r></a:p></p:txBody></p:sp>",
);
pub(crate) const SECOND: &str = concat!(
    "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Body\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\"/></p:nvPr></p:nvSpPr>",
    "<p:txBody><a:p><a:r><a:t>Second slide paragraph</a:t></a:r></a:p></p:txBody></p:sp>",
);
const NOTES_SHAPE: &str = concat!(
    "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Notes\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\"/></p:nvPr></p:nvSpPr>",
    "<p:txBody><a:p><a:r><a:t>Remember the lantern budget.</a:t></a:r></a:p></p:txBody></p:sp>",
    "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Slide Number\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"sldNum\"/></p:nvPr>",
    "</p:nvSpPr><p:txBody><a:p><a:fld type=\"slidenum\"><a:t>1</a:t></a:fld></a:p></p:txBody></p:sp>",
);

fn at(slide: u32, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Slide(slide)), marked: false }
}

pub(crate) fn table(rows: &str) -> String {
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"5\" name=\"Table\"/><p:cNvGraphicFramePr/>\
         <p:nvPr/></p:nvGraphicFramePr><a:graphic><a:graphicData \
         uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl>\
         <a:tblGrid><a:gridCol w=\"1\"/></a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"
    )
}

pub(crate) fn cell(text: &str) -> String {
    format!("<a:tc><a:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></a:txBody></a:tc>")
}

#[test]
fn powerpoint_slides_become_blocks_cited_by_slide() -> Tested<()> {
    let body = format!("{TITLE}{PARAGRAPH}");
    let bytes = deck(&[shown(&body), shown(SECOND)])?;
    let blocks = convert("talk.pptx", bytes)?;
    let expected = vec![
        at(1, Kind::Heading(1), "Harbor plan"),
        at(1, Kind::Paragraph, "First slide paragraph"),
        at(1, Kind::Item, "Collect lanterns"),
        at(2, Kind::Paragraph, "Second slide paragraph"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn powerpoint_speaker_notes_are_kept_and_marked_as_notes() -> Tested<()> {
    let bytes = deck(&[noted(SECOND, NOTES_SHAPE)])?;
    let blocks = convert("talk.pptx", bytes)?;
    let expected = vec![
        at(1, Kind::Paragraph, "Second slide paragraph"),
        at(1, Kind::Paragraph, "Notes: Remember the lantern budget."),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn powerpoint_hidden_slides_are_left_out_and_slide_numbers_stay() -> Tested<()> {
    let third = format!("{TITLE}{PARAGRAPH}");
    let slides = [shown(SECOND), Slide { body: TITLE, notes: Some(NOTES_SHAPE), hidden: true }, shown(&third)];
    let bytes = deck(&slides)?;
    let blocks = convert("talk.pptx", bytes)?;
    let expected = vec![
        at(1, Kind::Paragraph, "Second slide paragraph"),
        at(3, Kind::Heading(1), "Harbor plan"),
        at(3, Kind::Paragraph, "First slide paragraph"),
        at(3, Kind::Item, "Collect lanterns"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn powerpoint_tables_become_markdown() -> Tested<()> {
    let plain = format!(
        "{}{}",
        table(&format!(
            "<a:tr>{} {}</a:tr><a:tr>{} {}</a:tr>",
            cell("Name"),
            cell("Count"),
            cell("Lanterns"),
            cell("4")
        )),
        SECOND
    );
    let bytes = deck(&[shown(&plain)])?;
    let blocks = convert("talk.pptx", bytes)?;
    let expected = vec![
        at(1, Kind::Table, "| Name | Count |\n| --- | --- |\n| Lanterns | 4 |"),
        at(1, Kind::Paragraph, "Second slide paragraph"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn powerpoint_merged_table_cells_become_html() -> Tested<()> {
    let merged = format!(
        "{}{}",
        table(concat!(
            "<a:tr>",
            "<a:tc gridSpan=\"2\"><a:txBody><a:p><a:r><a:t>Region</a:t></a:r></a:p></a:txBody></a:tc>",
            "<a:tc hMerge=\"1\"><a:txBody><a:p/></a:txBody></a:tc>",
            "<a:tc rowSpan=\"2\"><a:txBody><a:p><a:r><a:t>Harbor</a:t></a:r></a:p></a:txBody></a:tc>",
            "</a:tr>",
            "<a:tr>",
            "<a:tc><a:txBody><a:p><a:r><a:t>West</a:t></a:r></a:p></a:txBody></a:tc>",
            "<a:tc><a:txBody><a:p><a:r><a:t>East</a:t></a:r></a:p></a:txBody></a:tc>",
            "<a:tc vMerge=\"1\"><a:txBody><a:p/></a:txBody></a:tc>",
            "</a:tr>",
        )),
        SECOND
    );
    let bytes = deck(&[shown(&merged)])?;
    let blocks = convert("talk.pptx", bytes)?;
    let html = concat!(
        "<table>\n",
        "<tr><td colspan=\"2\">Region</td><td rowspan=\"2\">Harbor</td></tr>\n",
        "<tr><td>West</td><td>East</td></tr>\n",
        "</table>"
    );
    assert_eq!(blocks, vec![at(1, Kind::Table, html), at(1, Kind::Paragraph, "Second slide paragraph")]);
    Ok(())
}

#[test]
fn powerpoint_pictures_are_named_by_their_alternative_text() -> Tested<()> {
    let picture = concat!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"Picture 1\" descr=\"A harbor chart\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr></p:pic>",
    );
    let body = format!("{TITLE}{picture}");
    let bytes = deck(&[shown(&body)])?;
    let blocks = convert("talk.pptx", bytes)?;
    let expected = vec![at(1, Kind::Heading(1), "Harbor plan"), at(1, Kind::Paragraph, "A harbor chart")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn powerpoint_text_is_read_past_the_properties_powerpoint_writes() -> Tested<()> {
    let body = concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Body\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/>",
        "<p:txBody><a:bodyPr/><a:lstStyle/>",
        "<a:p><a:pPr lvl=\"1\"><a:lnSpc/><a:buNone/></a:pPr>",
        "<a:r><a:rPr lang=\"en\"/><a:t>Opening</a:t></a:r><a:endParaRPr lang=\"en\"/></a:p>",
        "<a:p><a:endParaRPr lang=\"en\"/></a:p>",
        "<a:p><a:r><a:rPr lang=\"en\"/><a:t>Closing</a:t></a:r></a:p></p:txBody></p:sp>",
    );
    let rows = concat!(
        "<a:tr h=\"1\"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Shelf</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>",
        "<a:extLst/></a:tr>",
    );
    let notes = concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Notes\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\"/></p:nvPr></p:nvSpPr>",
        "<p:txBody><a:bodyPr/><a:p><a:endParaRPr lang=\"en\"/></a:p><a:p><a:r><a:t>Said aloud</a:t></a:r></a:p></p:txBody></p:sp>",
    );
    let slide = format!("{body}{}", table(rows));
    let blocks = convert("talk.pptx", deck(&[noted(&slide, notes)])?)?;
    let expected = vec![
        at(1, Kind::Paragraph, "Opening"),
        at(1, Kind::Paragraph, "Closing"),
        at(1, Kind::Table, "| Shelf |\n| --- |"),
        at(1, Kind::Paragraph, "Notes: Said aloud"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}
