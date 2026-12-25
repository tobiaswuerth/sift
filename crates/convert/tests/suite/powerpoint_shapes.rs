use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Files, NOTES_RELATION, Tested, convert, deck, noted, presentation_rels, rooted, shown, slide_xml};
use crate::powerpoint::{SECOND, cell, table};

fn at(slide: u32, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Slide(slide)), marked: false }
}

fn shape(attributes: &str, body: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Shape\"{attributes}/><p:cNvSpPr/>\
         <p:nvPr/></p:nvSpPr><p:txBody>{body}</p:txBody></p:sp>"
    )
}

#[test]
fn powerpoint_subtitles_hidden_and_ignored_placeholders_are_left_out() -> Tested<()> {
    let subtitle = concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Subtitle\"/><p:cNvSpPr/>",
        "<p:nvPr><p:ph type=\"subTitle\"/></p:nvPr></p:nvSpPr>",
        "<p:txBody><a:p><a:r><a:t>Harbor notes</a:t></a:r></a:p></p:txBody></p:sp>",
    );
    let hidden = concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Hidden\" hidden=\"1\"/><p:cNvSpPr/>",
        "<p:nvPr><p:ph type=\"sldNum\"/></p:nvPr></p:nvSpPr>",
        "<p:txBody><a:p><a:r><a:t>Secret</a:t></a:r></a:p></p:txBody></p:sp>",
    );
    let footer = concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Footer\"/><p:cNvSpPr/>",
        "<p:nvPr><p:ph type=\"ftr\"/></p:nvPr></p:nvSpPr>",
        "<p:txBody><a:p><a:r><a:t>Footer text</a:t></a:r></a:p></p:txBody></p:sp>",
    );
    let body = format!("{subtitle}{hidden}{footer}{SECOND}");
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    let expected = vec![at(1, Kind::Heading(2), "Harbor notes"), at(1, Kind::Paragraph, "Second slide paragraph")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn powerpoint_bullets_can_be_cleared_and_breaks_split_text() -> Tested<()> {
    let body = shape(
        "",
        concat!(
            "<a:p><a:pPr lvl=\"0\"><a:buNone/></a:pPr><a:r><a:t>Plain</a:t></a:r></a:p>",
            "<a:p><a:r><a:t>First</a:t></a:r><a:br/><a:r><a:t>Second</a:t></a:r></a:p>",
        ),
    );
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    let expected = vec![at(1, Kind::Paragraph, "Plain"), at(1, Kind::Paragraph, "First\nSecond")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn powerpoint_nested_tables_are_skipped() -> Tested<()> {
    let nested = concat!(
        "<a:tbl><a:tr/><a:tr><a:tc><a:txBody><a:p><a:r><a:t>Nested</a:t></a:r></a:p>",
        "</a:txBody></a:tc></a:tr></a:tbl>",
    );
    let body = table(&format!(
        "<a:tr>{}{}</a:tr>{nested}<a:tr>{}{}</a:tr>",
        cell("Name"),
        cell("Count"),
        cell("Lanterns"),
        cell("4")
    ));
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    let markdown = "| Name | Count |\n| --- | --- |\n| Lanterns | 4 |";
    assert_eq!(blocks, vec![at(1, Kind::Table, markdown)]);
    Ok(())
}

#[test]
fn powerpoint_cells_join_paragraphs_and_skip_merged_cells() -> Tested<()> {
    let body = table(&format!(
        "<a:tr>{}{}</a:tr><a:tr>\
         <a:tc><a:txBody><a:p><a:r><a:t>One</a:t></a:r></a:p>\
         <a:p><a:r><a:t>Two</a:t></a:r></a:p></a:txBody></a:tc>\
         <a:tc hMerge=\"1\"><a:txBody><a:p><a:r><a:t>Gone</a:t></a:r></a:p></a:txBody></a:tc>\
         </a:tr><a:tr>\
         <a:tc><a:txBody><a:p></a:p><a:p><a:r><a:t>Fresh</a:t></a:r></a:p></a:txBody></a:tc>\
         {}</a:tr>",
        cell("Name"),
        cell("Count"),
        cell("Four"),
    ));
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    let markdown = "| Name | Count |\n| --- | --- |\n| One Two |\n| Fresh | Four |";
    assert_eq!(blocks, vec![at(1, Kind::Table, markdown)]);
    Ok(())
}

#[test]
fn powerpoint_empty_rows_and_tables_are_ignored() -> Tested<()> {
    let body = format!("<a:tr></a:tr><a:tbl><a:tr></a:tr></a:tbl>{SECOND}");
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Second slide paragraph")]);
    Ok(())
}

#[test]
fn powerpoint_notes_referencing_their_slide_are_refused() -> Tested<()> {
    let slide = slide_xml(&shown(""));
    let slide_rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{NOTES_RELATION}\" Target=\"../slides/slide1.xml\"/>\
         </Relationships>"
    );
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", &crate::office::presentation_xml(1))
        .with("ppt/_rels/presentation.xml.rels", &presentation_rels(1))
        .with("ppt/slides/slide1.xml", &slide)
        .with("ppt/slides/_rels/slide1.xml.rels", &slide_rels)
        .zipped()?;
    let refusal = convert("cycle.pptx", bytes).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the deck uses the part `ppt/slides/slide1.xml` twice");
    Ok(())
}

#[test]
fn powerpoint_text_keeps_what_surrounds_an_element_inside_it() -> Tested<()> {
    let body = shape("", "<a:p><a:r><a:t>Before<a:p><a:r><a:t>inside</a:t></a:r></a:p> and after</a:t></a:r></a:p>");
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Before and after")]);
    Ok(())
}

#[test]
fn powerpoint_a_hidden_group_hides_the_shapes_inside_it() -> Tested<()> {
    let group = |attributes: &str, inside: &str| {
        format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"Group\"{attributes}/><p:cNvGrpSpPr/><p:nvPr/>\
             </p:nvGrpSpPr><p:grpSpPr/>{inside}</p:grpSp>"
        )
    };
    let line = |text: &str| shape("", &format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>"));
    let hidden = group(" hidden=\"1\"", &format!("{}{}", line("Unseen"), group("", &line("Unseen below"))));
    let body = format!("{hidden}{}", group("", &line("Seen in a group")));
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Seen in a group")]);
    Ok(())
}

#[test]
fn powerpoint_reads_the_choice_of_alternate_content_and_not_its_fallback() -> Tested<()> {
    let line = |text: &str| shape("", &format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>"));
    let body = format!(
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
         <mc:Choice Requires=\"p14\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        line("The newer form"),
        line("The older form")
    );
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "The newer form")]);
    Ok(())
}

#[test]
fn powerpoint_tells_no_description_of_a_hidden_picture_or_of_one_in_the_notes() -> Tested<()> {
    let picture = |more: &str| {
        let label = format!("<p:cNvPr id=\"6\" name=\"Picture 1\" descr=\"A harbor chart\"{more}/>");
        format!("<p:pic><p:nvPicPr>{label}<p:cNvPicPr/><p:nvPr/></p:nvPicPr></p:pic>")
    };
    let slide = format!("{SECOND}{}", picture(" hidden=\"1\""));
    let read = convert("talk.pptx", deck(&[noted(&slide, &picture(""))])?)?;
    assert_eq!(read, [at(1, Kind::Paragraph, "Second slide paragraph")]);
    Ok(())
}
