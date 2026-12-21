use sift_core::text::Kind;

use crate::office::{Docx, Tested, convert, notes, paragraph, placed, styled, word};

fn boxed(content: &str) -> String {
    format!("<w:r><w:rPr><w:noProof/></w:rPr>{}</w:r>", shape(content))
}

fn hidden_box(content: &str) -> String {
    format!("<w:r><w:rPr><w:vanish/></w:rPr>{}</w:r>", shape(content))
}

fn shape(content: &str) -> String {
    format!(
        "<mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing><wp:anchor>\
         <wp:docPr id=\"7\" name=\"Text Box 1\"/><a:graphic><a:graphicData \
         uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><wps:wsp><wps:cNvSpPr txBox=\"1\"/>\
         <wps:txbx><w:txbxContent>{content}</w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic>\
         </wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape id=\"Text Box 1\"><v:textbox>\
         <w:txbxContent>{content}</w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent>"
    )
}

#[test]
fn word_text_boxes_follow_their_host_paragraph_once() -> Tested<()> {
    let body = format!(
        "<w:p><w:r><w:t>Host before</w:t></w:r>{}<w:r><w:t xml:space=\"preserve\"> host after</w:t></w:r></w:p>{}",
        boxed(&paragraph("Boxed words")),
        paragraph("Next"),
    );
    let expected = vec![
        placed(1, Kind::Paragraph, "Host before host after"),
        placed(1, Kind::Paragraph, "Boxed words"),
        placed(1, Kind::Paragraph, "Next"),
    ];
    assert_eq!(convert("plan.docx", word(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_text_boxes_of_the_older_drawing_format_are_read() -> Tested<()> {
    let body = format!(
        "<w:p><w:r><w:t>Host</w:t></w:r><w:r><w:pict><v:shape id=\"Box\"><v:textbox><w:txbxContent>{}\
         </w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>",
        paragraph("Older box"),
    );
    let expected = vec![placed(1, Kind::Paragraph, "Host"), placed(1, Kind::Paragraph, "Older box")];
    assert_eq!(convert("plan.docx", word(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_text_boxes_hold_paragraphs_tables_and_boxes_in_order() -> Tested<()> {
    let table = "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>";
    let inner = format!("<w:p><w:r><w:t>Inner host</w:t></w:r>{}</w:p>", boxed(&paragraph("Innermost")));
    let content = format!(
        "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>Box title</w:t></w:r></w:p>{table}{inner}{}",
        paragraph("Box closing"),
    );
    let body = format!(
        "<w:p><w:r><w:t>Host</w:t></w:r>{}{}{}</w:p>",
        boxed(&content),
        boxed(&paragraph("Second box")),
        hidden_box(&paragraph("Hidden box")),
    );
    let expected = vec![
        placed(1, Kind::Paragraph, "Host"),
        placed(1, Kind::Heading(1), "Box title"),
        placed(1, Kind::Table, "| Cell |\n| --- |"),
        placed(1, Kind::Paragraph, "Inner host"),
        placed(1, Kind::Paragraph, "Innermost"),
        placed(1, Kind::Paragraph, "Box closing"),
        placed(1, Kind::Paragraph, "Second box"),
    ];
    assert_eq!(convert("plan.docx", styled(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_text_boxes_in_a_table_follow_the_table() -> Tested<()> {
    let body = format!(
        "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r>{}</w:p></w:tc></w:tr></w:tbl>{}",
        boxed(&paragraph("Boxed in a cell")),
        paragraph("After"),
    );
    let expected = vec![
        placed(1, Kind::Table, "| Cell |\n| --- |"),
        placed(1, Kind::Paragraph, "Boxed in a cell"),
        placed(1, Kind::Paragraph, "After"),
    ];
    assert_eq!(convert("plan.docx", word(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_text_boxes_neither_turn_pages_nor_hold_notes() -> Tested<()> {
    let content = "<w:p><w:r><w:t>upper</w:t><w:br w:type=\"page\"/><w:t>lower</w:t></w:r>\
                   <w:r><w:footnoteReference w:id=\"1\"/></w:r></w:p>";
    let body = format!("<w:p><w:r><w:t>Host</w:t></w:r>{}</w:p>{}", boxed(content), paragraph("After"));
    let footnotes = notes("footnote", "<w:footnote w:id=\"1\"><w:p><w:r><w:t>Note text</w:t></w:r></w:p></w:footnote>");
    let bytes = Docx::new(&body).linked("footnotes", "footnotes.xml", &footnotes).zipped()?;
    let expected = vec![
        placed(1, Kind::Paragraph, "Host"),
        placed(1, Kind::Paragraph, "upper\nlower"),
        placed(1, Kind::Paragraph, "After"),
    ];
    assert_eq!(convert("plan.docx", bytes)?, expected);
    Ok(())
}
