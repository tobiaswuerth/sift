use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{
    Docx, Tested, WORD_NAMESPACE, convert, joined, placed, style, styled, styled_paragraph, styles, word,
};

fn with_styles(body: &str, table: &str) -> Tested<Vec<Piece>> {
    convert("plan.docx", Docx::new(body).linked("styles", "styles.xml", &styles(table)).zipped()?)
}

fn paragraphs(styled: &[[&str; 2]]) -> String {
    styled.iter().map(|[style, text]| styled_paragraph(style, text)).collect()
}

#[test]
fn word_headings_are_read_from_the_style_table() -> Tested<()> {
    let table = [
        style("Standard", "Normal", ""),
        style("berschrift1", "heading 1", "<w:basedOn w:val=\"Standard\"/><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr>"),
        style("Titel", "Title", "<w:basedOn w:val=\"Standard\"/>"),
        style("Kapitel", "Chapter", "<w:pPr><w:keepNext/><w:outlineLvl w:val=\"2\"/></w:pPr>"),
        style("berschrift4", "heading 4", ""),
        style("Odd", "heading 3", "<w:pPr><w:outlineLvl w:val=\"x\"/></w:pPr>"),
        style("Deep", "heading 7", "<w:pPr><w:outlineLvl w:val=\"6\"/></w:pPr>"),
        style("Sixth", "Sixth", "<w:pPr><w:outlineLvl w:val=\"5\"/></w:pPr>"),
        style("Named6", "heading 6", ""),
        style("Named0", "heading 0", ""),
        style("Far", "Heading 9", ""),
        style("Mixed", "heading 1", "<w:pPr><w:outlineLvl w:val=\"2\"/></w:pPr>"),
    ]
    .concat();
    let body = paragraphs(&[
        ["berschrift1", "Arrival"],
        ["Titel", "Guide"],
        ["Kapitel", "Holdings"],
        ["berschrift4", "Shelves"],
        ["Odd", "Ledgers"],
        ["Deep", "Footing"],
        ["Sixth", "Margin note"],
        ["Named6", "Small print"],
        ["Named0", "Nothing"],
        ["Far", "Margin"],
        ["Mixed", "Outline first"],
        ["Heading2", "Unknown"],
    ]);
    let expected = vec![
        placed(1, Kind::Heading(1), "Arrival"),
        placed(1, Kind::Heading(1), "Guide"),
        placed(1, Kind::Heading(3), "Holdings"),
        placed(1, Kind::Heading(4), "Shelves"),
        placed(1, Kind::Heading(3), "Ledgers"),
        placed(1, Kind::Paragraph, "Footing"),
        placed(1, Kind::Heading(6), "Margin note"),
        placed(1, Kind::Heading(6), "Small print"),
        placed(1, Kind::Paragraph, "Nothing"),
        placed(1, Kind::Paragraph, "Margin"),
        placed(1, Kind::Heading(3), "Outline first"),
        placed(1, Kind::Paragraph, "Unknown"),
    ];
    assert_eq!(with_styles(&body, &table)?, expected);
    Ok(())
}

#[test]
fn word_without_a_style_table_reads_paragraphs() -> Tested<()> {
    let body = paragraphs(&[["Heading1", "Arrival"], ["Title", "Guide"]]);
    let expected = vec![placed(1, Kind::Paragraph, "Arrival"), placed(1, Kind::Paragraph, "Guide")];
    assert_eq!(convert("plan.docx", word(&body)?)?, expected);
    let missing = Docx::new(&body).link("styles", "styles.xml").zipped()?;
    assert_eq!(convert("plan.docx", missing)?, expected);
    let unlinked = Docx::new(&body).with("word/styles.xml", &styles(&style("Heading1", "heading 1", ""))).zipped()?;
    assert_eq!(convert("plan.docx", unlinked)?, expected);
    Ok(())
}

#[test]
fn word_styles_inherit_through_based_on_and_stop_at_loops() -> Tested<()> {
    let table = [
        style("Base", "heading 2", ""),
        style("Chapter", "Chapter", "<w:basedOn w:val=\"Base\"/>"),
        style("Section", "Section", "<w:basedOn w:val=\"Chapter\"/>"),
        style("Ring", "Ring", "<w:basedOn w:val=\"Loop\"/>"),
        style("Loop", "Loop", "<w:basedOn w:val=\"Ring\"/>"),
        style("Myself", "Myself", "<w:basedOn w:val=\"Myself\"/>"),
        style("Bullet", "List Bullet", "<w:pPr><w:numPr><w:numId w:val=\"5\"/></w:numPr></w:pPr>"),
        style("Tasks", "Tasks", "<w:basedOn w:val=\"Bullet\"/>"),
        style(
            "Plain",
            "Plain",
            "<w:basedOn w:val=\"Bullet\"/><w:pPr><w:numPr><w:numId w:val=\"0\"/></w:numPr></w:pPr>",
        ),
        style("Lettered", "Subtitle", "<w:pPr><w:numPr><w:ilvl w:val=\"1\"/></w:numPr></w:pPr>"),
    ]
    .concat();
    let body = paragraphs(&[
        ["Chapter", "Arrival"],
        ["Section", "Rooms"],
        ["Ring", "Circle"],
        ["Myself", "Mirror"],
        ["Tasks", "Pencil"],
        ["Plain", "Desk"],
        ["Lettered", "Subtitle"],
    ]);
    let expected = vec![
        placed(1, Kind::Heading(2), "Arrival"),
        placed(1, Kind::Heading(2), "Rooms"),
        placed(1, Kind::Paragraph, "Circle"),
        placed(1, Kind::Paragraph, "Mirror"),
        placed(1, Kind::Item, "Pencil"),
        placed(1, Kind::Paragraph, "Desk"),
        placed(1, Kind::Paragraph, "Subtitle"),
    ];
    assert_eq!(with_styles(&body, &table)?, expected);
    Ok(())
}

#[test]
fn word_style_inheritance_is_followed_sixteen_styles_deep() -> Tested<()> {
    let based = |depth: u32| format!("<w:basedOn w:val=\"Depth{}\"/>", depth.saturating_add(1));
    let mut table: String = (1..17).map(|depth| style(&format!("Depth{depth}"), "Step", &based(depth))).collect();
    table.push_str(&style("Depth17", "heading 1", ""));
    let body = paragraphs(&[["Depth2", "Reached"], ["Depth1", "Beyond"]]);
    let expected = vec![placed(1, Kind::Heading(1), "Reached"), placed(1, Kind::Paragraph, "Beyond")];
    assert_eq!(with_styles(&body, &table)?, expected);
    Ok(())
}

#[test]
fn word_paragraph_properties_override_their_style() -> Tested<()> {
    let own = |style: &str, properties: &str, text: &str| {
        format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{properties}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
    };
    let numbered = |number: &str| format!("<w:numPr><w:ilvl w:val=\"0\"/>{number}</w:numPr>");
    let body = [
        own("Heading1", "<w:outlineLvl w:val=\"1\"/>", "Raised"),
        own("Heading1", "<w:outlineLvl w:val=\"9\"/>", "Body level"),
        own("ListBullet", &numbered("<w:numId w:val=\"0\"/>"), "Not a bullet"),
        own("ListParagraph", &numbered("<w:numId w:val=\"3\"/>"), "Numbered"),
        own("Normal", &numbered(""), "Indented"),
        own("ListBullet", &numbered(""), "Still a bullet"),
        own("Heading1", &numbered("<w:numId w:val=\"2\"/>"), "Numbered heading"),
        own("Normal", &numbered("<w:numId/>"), "Unnumbered"),
    ]
    .concat();
    let expected = vec![
        placed(1, Kind::Heading(2), "Raised"),
        placed(1, Kind::Paragraph, "Body level"),
        placed(1, Kind::Paragraph, "Not a bullet"),
        placed(1, Kind::Item, "Numbered"),
        placed(1, Kind::Paragraph, "Indented"),
        placed(1, Kind::Item, "Still a bullet"),
        placed(1, Kind::Heading(1), "Numbered heading"),
        placed(1, Kind::Paragraph, "Unnumbered"),
    ];
    assert_eq!(convert("plan.docx", styled(&body)?)?, expected);
    Ok(())
}

#[test]
fn word_non_heading_styles_and_outline_levels_are_tolerated() -> Tested<()> {
    let body = concat!(
        "<w:p><w:pPr><w:pStyle w:val=\"Normal\"/></w:pPr><w:r><w:t>Plain</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:outlineLvl w:val=\"10\"/></w:pPr><w:r><w:t>Other</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:pStyle w:val=\"ListParagraph\"/><w:outlineLvl w:val=\"high\"/></w:pPr>",
        "<w:r><w:t>Span</w:t></w:r></w:p>",
    );
    let expected = vec![
        placed(1, Kind::Paragraph, "Plain"),
        placed(1, Kind::Paragraph, "Other"),
        placed(1, Kind::Paragraph, "Span"),
    ];
    assert_eq!(convert("plan.docx", styled(body)?)?, expected);
    Ok(())
}

#[test]
fn word_elements_are_known_by_their_namespace_not_their_prefix() -> Tested<()> {
    let document = format!(
        "<?xml version=\"1.0\"?><x:document xmlns:x=\"{WORD_NAMESPACE}\" xmlns:o=\"urn:example:other\"><x:body>\
         <x:p><x:pPr><x:pStyle x:val=\"Heading1\"/></x:pPr><x:r><x:t>Prefixed</x:t></x:r></x:p>\
         <x:p><x:r><o:t>Other</o:t><x:t>Own</x:t></x:r></x:p><o:p><x:r><x:t>Outside</x:t></x:r></o:p>\
         </x:body></x:document>"
    );
    let table = format!(
        "<?xml version=\"1.0\"?><s:styles xmlns:s=\"{WORD_NAMESPACE}\">\
         <s:style s:type=\"paragraph\" s:styleId=\"Heading1\"><s:name s:val=\"heading 1\"/></s:style></s:styles>"
    );
    let bytes = Docx::at("word/document.xml", &document).linked("styles", "styles.xml", &table).zipped()?;
    let expected = vec![placed(1, Kind::Heading(1), "Prefixed"), placed(1, Kind::Paragraph, "Own")];
    assert_eq!(convert("plan.docx", bytes)?, expected);
    Ok(())
}

#[test]
fn word_parts_are_found_through_relationships_not_fixed_paths() -> Tested<()> {
    let document = crate::office::document(&styled_paragraph("Heading1", "Elsewhere"));
    let table = styles(&style("Heading1", "heading 1", ""));
    let bytes = Docx::at("docs/main.xml", &document).linked("styles", "look/table.xml", &table).zipped()?;
    assert_eq!(convert("plan.docx", bytes)?, vec![placed(1, Kind::Heading(1), "Elsewhere")]);
    Ok(())
}

#[test]
fn word_styles_of_other_kinds_or_without_an_id_are_passed_over() -> Tested<()> {
    let table = concat!(
        "<w:docDefaults><w:pPrDefault><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr></w:pPrDefault></w:docDefaults>",
        "<w:latentStyles><w:lsdException w:name=\"heading 1\"/></w:latentStyles>",
        "<w:style w:type=\"character\" w:styleId=\"Strong\"><w:name w:val=\"heading 1\"/></w:style>",
        "<w:style w:type=\"paragraph\"><w:name w:val=\"heading 2\"/></w:style>",
        "<w:style w:styleId=\"Untyped\"><w:name w:val=\"heading 5\"/></w:style>",
        "<w:style w:type=\"paragraph\" w:styleId=\"Twice\"><w:name w:val=\"heading 1\"/></w:style>",
        "<w:style w:type=\"paragraph\" w:styleId=\"Twice\"><w:name w:val=\"heading 2\"/></w:style>",
    );
    let body = paragraphs(&[["Strong", "Bold"], ["Untyped", "Fifth"], ["Twice", "First wins"]]);
    let expected = vec![
        placed(1, Kind::Paragraph, "Bold"),
        placed(1, Kind::Heading(5), "Fifth"),
        placed(1, Kind::Heading(1), "First wins"),
    ];
    assert_eq!(with_styles(&body, table)?, expected);
    Ok(())
}

#[test]
fn word_style_tables_beyond_the_limit_are_refused() -> Tested<()> {
    let many = |count: usize| joined(0..count, |index| format!("<w:style w:styleId=\"S{index}\"/>"));
    let body = styled_paragraph("S1", "Kept");
    assert_eq!(with_styles(&body, &many(65_536))?, vec![placed(1, Kind::Paragraph, "Kept")]);
    let refusal = with_styles(&body, &many(65_537)).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the file defines more styles than the converter reads");
    Ok(())
}
