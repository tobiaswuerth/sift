use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Docx, Tested, convert, joined, paragraph, placed, style, styled, styled_paragraph, styles, word};

const MARK: &str = "<w:lastRenderedPageBreak/>";

fn marked(text: &str) -> String {
    format!("<w:p><w:r>{MARK}<w:t>{text}</w:t></w:r></w:p>")
}

fn sectioned(text: &str, kind: &str) -> String {
    format!(
        "<w:p><w:pPr><w:sectPr>{kind}<w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"
    )
}

fn broken(text: &str) -> String {
    format!("<w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn pages(blocks: &[Piece]) -> Vec<Option<Place>> {
    blocks.iter().map(|block| block.place.clone()).collect()
}

#[test]
fn word_rendered_marks_alone_start_pages() -> Tested<()> {
    let body = [
        styled_paragraph("Title", "Guide"),
        paragraph("Arrival"),
        "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>".to_owned(),
        marked("Holdings"),
        paragraph("The table"),
        sectioned("", ""),
        marked("Long text"),
        broken("Paragraph one"),
        marked("Paragraph two"),
        marked("Paragraph three"),
        marked("Paragraph four"),
    ]
    .concat();
    let blocks = convert("guide.docx", styled(&body)?)?;
    let expected = vec![
        placed(1, Kind::Heading(1), "Guide"),
        placed(1, Kind::Paragraph, "Arrival"),
        placed(2, Kind::Paragraph, "Holdings"),
        placed(2, Kind::Paragraph, "The table"),
        placed(3, Kind::Paragraph, "Long text"),
        placed(3, Kind::Paragraph, "Paragraph one"),
        placed(4, Kind::Paragraph, "Paragraph two"),
        placed(5, Kind::Paragraph, "Paragraph three"),
        placed(6, Kind::Paragraph, "Paragraph four"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_explicit_breaks_start_pages_where_no_marks_were_rendered() -> Tested<()> {
    let body = [
        paragraph("One"),
        "<w:p><w:r><w:t>Before</w:t><w:br w:type=\"page\"/><w:t>After</w:t></w:r></w:p>".to_owned(),
        broken("Chapter"),
        sectioned("Closing a section", ""),
        sectioned("Continuous end", "<w:type w:val=\"continuous\"/>"),
        sectioned("Column end", "<w:type w:val=\"nextColumn\"/>"),
        sectioned("Odd end", "<w:type w:val=\"oddPage\"/>"),
        sectioned("Even end", "<w:type w:val=\"evenPage\"/>"),
        sectioned("Next end", "<w:type w:val=\"nextPage\"/>"),
        sectioned("Untyped end", "<w:type/>"),
        paragraph("Last"),
    ]
    .concat();
    let blocks = convert("plan.docx", word(&body)?)?;
    let expected = vec![
        placed(1, Kind::Paragraph, "One"),
        placed(1, Kind::Paragraph, "Before"),
        placed(2, Kind::Paragraph, "After"),
        placed(3, Kind::Paragraph, "Chapter"),
        placed(3, Kind::Paragraph, "Closing a section"),
        placed(3, Kind::Paragraph, "Continuous end"),
        placed(3, Kind::Paragraph, "Column end"),
        placed(4, Kind::Paragraph, "Odd end"),
        placed(5, Kind::Paragraph, "Even end"),
        placed(6, Kind::Paragraph, "Next end"),
        placed(7, Kind::Paragraph, "Untyped end"),
        placed(8, Kind::Paragraph, "Last"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_a_page_break_before_starts_a_page_only_where_one_is_not_starting() -> Tested<()> {
    let table = style("Chapter", "heading 1", "<w:pPr><w:pageBreakBefore/><w:outlineLvl w:val=\"0\"/></w:pPr>");
    let body = [
        broken("First"),
        paragraph("Text"),
        "<w:p><w:pPr><w:pageBreakBefore w:val=\"0\"/></w:pPr><w:r><w:t>Not broken</w:t></w:r></w:p>".to_owned(),
        "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>".to_owned(),
        broken("Right after a break"),
        styled_paragraph("Chapter", "Styled chapter"),
        "<w:p><w:pPr><w:pStyle w:val=\"Chapter\"/><w:pageBreakBefore w:val=\"false\"/></w:pPr>\
         <w:r><w:t>Unbroken chapter</w:t></w:r></w:p>"
            .to_owned(),
    ]
    .concat();
    let bytes = Docx::new(&body).linked("styles", "styles.xml", &styles(&table)).zipped()?;
    let expected = vec![
        placed(1, Kind::Paragraph, "First"),
        placed(1, Kind::Paragraph, "Text"),
        placed(1, Kind::Paragraph, "Not broken"),
        placed(2, Kind::Paragraph, "Right after a break"),
        placed(3, Kind::Heading(1), "Styled chapter"),
        placed(3, Kind::Heading(1), "Unbroken chapter"),
    ];
    assert_eq!(convert("plan.docx", bytes)?, expected);
    Ok(())
}

#[test]
fn word_hidden_breaks_start_no_page() -> Tested<()> {
    let body = [
        paragraph("One"),
        "<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:br w:type=\"page\"/></w:r><w:r><w:t>Two</w:t></w:r></w:p>".to_owned(),
        "<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>".to_owned(),
        broken("After an empty table"),
    ]
    .concat();
    let expected = vec![
        placed(1, Kind::Paragraph, "One"),
        placed(1, Kind::Paragraph, "Two"),
        placed(2, Kind::Paragraph, "After an empty table"),
    ];
    assert_eq!(convert("plan.docx", word(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_rendered_marks_overrule_every_explicit_break() -> Tested<()> {
    let body = [
        paragraph("One"),
        broken("Two"),
        sectioned("Three", ""),
        "<w:p><w:r><w:t>Four</w:t><w:br w:type=\"page\"/><w:t>Five</w:t></w:r></w:p>".to_owned(),
        marked("Six"),
    ]
    .concat();
    let expected = vec![
        placed(1, Kind::Paragraph, "One"),
        placed(1, Kind::Paragraph, "Two"),
        placed(1, Kind::Paragraph, "Three"),
        placed(1, Kind::Paragraph, "Four\nFive"),
        placed(2, Kind::Paragraph, "Six"),
    ];
    assert_eq!(convert("plan.docx", word(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_page_marks_in_empty_paragraphs_still_start_pages() -> Tested<()> {
    let body = [marked("After"), format!("<w:p><w:r>{MARK}</w:r></w:p>"), paragraph("Last")].concat();
    let blocks = convert("plan.docx", word(&body)?)?;
    let expected = vec![placed(2, Kind::Paragraph, "After"), placed(3, Kind::Paragraph, "Last")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_long_tables_are_placed_on_the_page_of_each_part() -> Tested<()> {
    let row = |text: String| format!("<w:tr><w:tc>{}</w:tc></w:tr>", paragraph(&text));
    let numbered = |number: usize| row(format!("Row {number}"));
    let marked = format!("<w:tr><w:tc><w:p><w:r>{MARK}<w:t>Row 65</w:t></w:r></w:p></w:tc></w:tr>");
    let rows = [joined(0..65, numbered), marked, joined(66..70, numbered)].concat();
    let body = format!("<w:tbl>{rows}</w:tbl>{}", paragraph("After"));
    let blocks = convert("plan.docx", word(&body)?)?;
    assert_eq!(pages(&blocks), vec![Some(Place::Page(1)), Some(Place::Page(2)), Some(Place::Page(2))]);
    let second = blocks.get(1).map_or("", |block| block.text.as_str());
    assert!(second.starts_with("| Row 0 |\n| --- |\n| Row 65 |"), "{second}");
    Ok(())
}

#[test]
fn word_tables_start_on_the_page_of_their_first_row_and_count_nested_marks() -> Tested<()> {
    let nested = format!("<w:tbl><w:tr><w:tc><w:p><w:r>{MARK}<w:t>Inner</w:t></w:r></w:p></w:tc></w:tr></w:tbl>");
    let body = format!(
        "{}<w:tbl><w:tr><w:tc><w:p><w:r>{MARK}<w:t>Top</w:t></w:r></w:p></w:tc></w:tr></w:tbl>\
         <w:tbl><w:tr><w:tc>{}</w:tc></w:tr><w:tr><w:tc>{nested}</w:tc></w:tr></w:tbl>{}",
        paragraph("Before"),
        paragraph("Head"),
        paragraph("After"),
    );
    let expected = vec![
        placed(1, Kind::Paragraph, "Before"),
        placed(2, Kind::Table, "| Top |\n| --- |"),
        placed(2, Kind::Table, "| Head |\n| --- |\n| Inner |"),
        placed(3, Kind::Paragraph, "After"),
    ];
    assert_eq!(convert("plan.docx", word(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_cells_that_cross_a_page_side_by_side_cross_it_once() -> Tested<()> {
    let split = format!("<w:tc><w:p><w:r><w:t>one</w:t></w:r><w:r>{MARK}<w:t>two</w:t></w:r></w:p></w:tc>");
    let long = format!("<w:tc>{0}{0}</w:tc>", format!("<w:p><w:r>{MARK}<w:t>three</w:t></w:r></w:p>"));
    let after = |cells: &str| -> Tested<Option<Place>> {
        let body = format!("<w:tbl><w:tr>{cells}</w:tr></w:tbl>{}", paragraph("After"));
        Ok(pages(&convert("plan.docx", word(&body)?)?).into_iter().last().flatten())
    };
    assert_eq!(after(&split)?, Some(Place::Page(2)));
    assert_eq!(after(&split.repeat(3))?, Some(Place::Page(2)));
    assert_eq!(after(&format!("{split}{long}{split}"))?, Some(Place::Page(3)));
    let inner = format!("<w:tc><w:tbl>{}</w:tbl></w:tc>", format!("<w:tr>{split}{split}</w:tr>").repeat(3));
    assert_eq!(after(&format!("{split}{inner}"))?, Some(Place::Page(4)));
    Ok(())
}
