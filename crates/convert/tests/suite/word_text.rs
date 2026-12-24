use sift_core::text::Kind;

use crate::office::{Tested, convert, placed, word};

#[test]
fn word_marks_split_text_into_tabs_and_lines() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t xml:space=\"preserve\">Harbor</w:t><w:tab/><w:t>lanterns</w:t>",
        "<w:cr/><w:t>next</w:t><w:noBreakHyphen/><w:t>line</w:t><w:br/><w:t>end</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>light</w:t><w:softHyphen/><w:t>house</w:t><w:sym w:font=\"Symbol\" w:char=\"F0B7\"/>",
        "<w:br w:type=\"textWrapping\"/><w:t>keeper</w:t><w:br w:type=\"column\"/><w:t>log</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![
        placed(1, Kind::Paragraph, "Harbor\tlanterns\nnext-line\nend"),
        placed(1, Kind::Paragraph, "lighthouse•\nkeeper\nlog"),
    ];
    assert_eq!(blocks, expected);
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
    let expected = vec![placed(1, Kind::Paragraph, "One"), placed(1, Kind::Paragraph, "Two")];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_vanish_switched_off_tracked_away_or_on_the_paragraph_mark_hides_nothing() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:rPr><w:b/><w:vanish w:val=\"0\"/></w:rPr><w:t>Shown</w:t></w:r>",
        "<w:r><w:rPr><w:vanish w:val=\"false\"/></w:rPr><w:t xml:space=\"preserve\"> plainly</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:rPr><w:vanish/></w:rPr></w:pPr><w:r><w:t>Marked</w:t></w:r></w:p>",
        "<w:p><w:r><w:rPr><w:rPrChange w:id=\"4\" w:author=\"A\"><w:rPr><w:vanish/></w:rPr></w:rPrChange></w:rPr>",
        "<w:t>Once hidden</w:t></w:r><w:r><w:rPr><w:vanish w:val=\"1\"/></w:rPr><w:t>gone</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![
        placed(1, Kind::Paragraph, "Shown plainly"),
        placed(1, Kind::Paragraph, "Marked"),
        placed(1, Kind::Paragraph, "Once hidden"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_alternative_text_falls_back_to_title_and_skips_hidden() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t>Harbor</w:t><w:drawing><wp:anchor>",
        "<wp:docPr id=\"1\" name=\"Chart 1\" descr=\" \" title=\"A chart\"/></wp:anchor></w:drawing></w:r></w:p>",
        "<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:drawing><wp:inline>",
        "<wp:docPr id=\"2\" descr=\"Hidden\"/></wp:inline></w:drawing></w:r>",
        "<w:r><w:t xml:space=\"preserve\">Kept </w:t></w:r><w:r><w:drawing><wp:inline>",
        "<wp:docPr id=\"3\" name=\"Picture 3\"/></wp:inline></w:drawing></w:r></w:p>",
        "<w:p><w:r><w:t xml:space=\"preserve\">Spaced </w:t></w:r><w:r><w:drawing><wp:inline>",
        "<wp:docPr id=\"4\" descr=\"map\"/></wp:inline></w:drawing></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![
        placed(1, Kind::Paragraph, "Harbor"),
        placed(1, Kind::Paragraph, "A chart"),
        placed(1, Kind::Paragraph, "Kept"),
        placed(1, Kind::Paragraph, "Spaced"),
        placed(1, Kind::Paragraph, "map"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_wrappers_around_runs_and_paragraphs_hold_content() -> Tested<()> {
    let body = concat!(
        "<w:p><w:hyperlink r:id=\"rId9\"><w:r><w:t>Link</w:t></w:r></w:hyperlink>",
        "<w:smartTag w:element=\"place\"><w:r><w:t xml:space=\"preserve\"> place</w:t></w:r></w:smartTag>",
        "<w:customXml w:element=\"note\"><w:r><w:t xml:space=\"preserve\"> custom</w:t></w:r></w:customXml>",
        "<w:fldSimple w:instr=\" PAGE \"><w:r><w:t xml:space=\"preserve\"> 7</w:t></w:r></w:fldSimple>",
        "<w:bdo w:val=\"rtl\"><w:r><w:t xml:space=\"preserve\"> bdo</w:t></w:r></w:bdo>",
        "<w:dir w:val=\"rtl\"><w:r><w:t xml:space=\"preserve\"> dir</w:t></w:r></w:dir>",
        "<w:sdt><w:sdtPr><w:alias w:val=\"Field\"/><w:rPr><w:vanish/></w:rPr></w:sdtPr>",
        "<w:sdtContent><w:r><w:t xml:space=\"preserve\"> control</w:t></w:r></w:sdtContent></w:sdt>",
        "<w:moveTo w:id=\"5\"><w:r><w:t xml:space=\"preserve\"> moved</w:t></w:r></w:moveTo>",
        "<w:r><z:future xmlns:z=\"urn:example:future\"><w:t xml:space=\"preserve\"> future</w:t></z:future></w:r></w:p>",
        "<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val=\"Cover\"/></w:docPartObj></w:sdtPr>",
        "<w:sdtContent><w:p><w:r><w:t>Block control</w:t></w:r></w:p></w:sdtContent></w:sdt>",
        "<w:customXml w:element=\"section\"><w:p><w:r><w:t>Block custom</w:t></w:r></w:p></w:customXml>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![
        placed(1, Kind::Paragraph, "Link place custom 7 bdo dir control moved future"),
        placed(1, Kind::Paragraph, "Block control"),
        placed(1, Kind::Paragraph, "Block custom"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_deletions_moves_field_codes_and_fallbacks_are_passed_over() -> Tested<()> {
    let body = concat!(
        "<w:p><w:r><w:t xml:space=\"preserve\">Kept </w:t></w:r>",
        "<w:del w:id=\"1\" w:author=\"A\"><w:r><w:tab/><w:delText>old</w:delText></w:r></w:del>",
        "<w:moveFrom w:id=\"2\" w:author=\"A\"><w:r><w:t>away</w:t></w:r></w:moveFrom>",
        "<w:r><w:t>text</w:t></w:r></w:p>",
        "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> DATE </w:instrText></w:r>",
        "<w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>May</w:t></w:r>",
        "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r><w:r><w:delInstrText>PAGE</w:delInstrText></w:r></w:p>",
        "<w:p><w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:t>Chosen</w:t></mc:Choice>",
        "<mc:Fallback><w:t>Fallback</w:t></mc:Fallback></mc:AlternateContent></w:r></w:p>",
        "<w:del w:id=\"6\"><w:p><w:r><w:t>Deleted block</w:t></w:r></w:p></w:del>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let expected = vec![
        placed(1, Kind::Paragraph, "Kept text"),
        placed(1, Kind::Paragraph, "May"),
        placed(1, Kind::Paragraph, "Chosen"),
    ];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn word_text_holding_an_element_keeps_its_letters() -> Tested<()> {
    let body = "<w:p><w:r><w:t>Before<w:p/> after</w:t></w:r></w:p>";
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![placed(1, Kind::Paragraph, "Before after")]);
    Ok(())
}

#[test]
fn word_pieces_outside_a_paragraph_are_not_text() -> Tested<()> {
    let body = concat!(
        "<w:r><w:t>Loose run</w:t></w:r>",
        "<w:bookmarkStart w:id=\"0\" w:name=\"start\"/><w:p><w:r><w:t>Inside</w:t></w:r></w:p>",
        "<w:bookmarkEnd w:id=\"0\"/><w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![placed(1, Kind::Paragraph, "Inside")]);
    Ok(())
}
