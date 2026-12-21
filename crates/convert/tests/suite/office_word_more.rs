use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Tested, convert, word};

fn at(page: u32, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Page(page)), marked: false }
}

#[test]
fn word_row_properties_keep_and_skip_rows() -> Tested<()> {
    let body = concat!(
        "<w:tbl>",
        "<w:tr><w:trPr><w:cantSplit/><w:trPr></w:trPr></w:trPr>",
        "<w:tc><w:p><w:r><w:t>Name</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:p><w:r><w:t>Count</w:t></w:r></w:p></w:tc></w:tr>",
        "<w:tr><w:trPr><w:del/></w:trPr>",
        "<w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr>",
        "<w:p><w:r><w:t>Gone</w:t></w:r></w:p></w:tc></w:tr>",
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
fn word_empty_rows_and_tables_are_ignored() -> Tested<()> {
    let body = concat!("<w:tr></w:tr>", "<w:tbl><w:tr></w:tr></w:tbl>", "<w:p><w:r><w:t>After</w:t></w:r></w:p>",);
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "After")]);
    Ok(())
}

#[test]
fn word_cells_join_paragraphs_and_skip_empty_ones() -> Tested<()> {
    let body = concat!(
        "<w:tbl><w:tr>",
        "<w:tc><w:p></w:p><w:p><w:r><w:t>One</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>Two</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:p><w:r><w:t>Count</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
        "<w:p></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let table = "| One Two | Count |\n| --- | --- |";
    assert_eq!(blocks, vec![at(1, Kind::Table, table), at(1, Kind::Paragraph, "After")]);
    Ok(())
}

#[test]
fn word_vertical_merge_without_anchor_is_ignored() -> Tested<()> {
    let body = concat!(
        "<w:tbl><w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr>",
        "<w:p><w:r><w:t>Orphan</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
        "<w:p><w:r><w:t>After</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "After")]);
    Ok(())
}

#[test]
fn word_marks_split_text_into_tabs_and_lines() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t xml:space=\"preserve\">Harbor</w:t><w:tab/><w:t>lanterns</w:t>",
        "<w:cr/><w:t>next</w:t><w:noBreakHyphen/><w:t>line</w:t><w:br/><w:t>end</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Harbor\tlanterns\nnext-line\nend")]);
    Ok(())
}

#[test]
fn word_hidden_runs_drop_breaks_and_page_breaks() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t>One</w:t></w:r></w:p>",
        "<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:tab/><w:br/><w:t>secret</w:t>",
        "<w:lastRenderedPageBreak/><w:br w:type=\"page\"/></w:r>",
        "<w:r><w:t>Two</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![at(1, Kind::Paragraph, "One"), at(1, Kind::Paragraph, "Two")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_page_breaks_without_text_or_inside_body_split_pages() -> Tested<()> {
    let body = concat!(
        "<w:p><w:lastRenderedPageBreak/><w:r><w:t>After</w:t></w:r></w:p>",
        "<w:lastRenderedPageBreak/>",
        "<w:p><w:r><w:t>Last</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![at(2, Kind::Paragraph, "After"), at(3, Kind::Paragraph, "Last")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_non_heading_styles_outline_and_span_are_tolerated() -> Tested<()> {
    let body = concat!(
        "<w:p><w:pPr><w:pStyle w:val=\"Normal\"/></w:pPr><w:r><w:t>Plain</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:outlineLvl w:val=\"10\"/></w:pPr><w:r><w:t>Other</w:t></w:r></w:p>",
        "<w:p><w:gridSpan w:val=\"2\"/><w:r><w:t>Span</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected =
        vec![at(1, Kind::Paragraph, "Plain"), at(1, Kind::Paragraph, "Other"), at(1, Kind::Paragraph, "Span")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_alternative_text_falls_back_to_title_and_skips_hidden() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t>Harbor</w:t><w:drawing>",
        "<wp:docPr id=\"1\" title=\"A chart\"/></w:drawing></w:r></w:p>",
        "<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:drawing>",
        "<wp:docPr id=\"2\" descr=\"Hidden\"/></w:drawing></w:r>",
        "<w:r><w:t>Kept</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![at(1, Kind::Paragraph, "Harbor A chart"), at(1, Kind::Paragraph, "Kept")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_nested_paragraph_closes_text_outside_text_spot() -> Tested<()> {
    let body = concat!("<w:p><w:r><w:t>Before<w:p></w:p></w:t></w:r></w:p>", "<w:p><w:r><w:t>After</w:t></w:r></w:p>",);
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "After")]);
    Ok(())
}

#[test]
fn word_empty_elements_inside_deleted_content_are_skipped() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t xml:space=\"preserve\">Kept </w:t></w:r>",
        "<w:del w:id=\"1\"><w:tab/></w:del>",
        "<w:r><w:t>text</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Kept text")]);
    Ok(())
}
