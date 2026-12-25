use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Docx, Tested, convert, joined, notes, paragraph, placed};

const SEPARATORS: &str = concat!(
    "<w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>",
    "<w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:r><w:t>line</w:t></w:r></w:p></w:footnote>",
    "<w:footnote w:type=\"continuationNotice\" w:id=\"-2\"><w:p><w:r><w:t>continued</w:t></w:r></w:p></w:footnote>",
);

fn note(kind: &str, id: &str, text: &str) -> String {
    format!(
        "<w:{kind} w:id=\"{id}\"><w:p><w:pPr><w:pStyle w:val=\"FootnoteText\"/></w:pPr><w:r><w:rPr>\
         <w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:{kind}Ref/></w:r><w:r>\
         <w:t xml:space=\"preserve\"> {text}</w:t></w:r></w:p></w:{kind}>"
    )
}

fn reference(kind: &str, id: &str) -> String {
    format!("<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:{kind}Reference w:id=\"{id}\"/></w:r>")
}

fn noted(text: &str, references: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r>{references}</w:p>")
}

fn with_notes(body: &str, footnotes: &str, endnotes: &str) -> Tested<Vec<Piece>> {
    let bytes = Docx::new(body)
        .linked("footnotes", "footnotes.xml", &notes("footnote", footnotes))
        .linked("endnotes", "endnotes.xml", &notes("endnote", endnotes))
        .zipped()?;
    convert("plan.docx", bytes)
}

#[test]
fn word_notes_follow_the_paragraph_that_references_them() -> Tested<()> {
    let body = [
        noted("Opening day.", &reference("footnote", "1")),
        noted("Closing day.", &reference("endnote", "1")),
        paragraph("After"),
    ]
    .concat();
    let footnotes = format!("{SEPARATORS}{}", note("footnote", "1", "The date is in the chronicle."));
    let endnotes = note("endnote", "1", "The hour is in the ledger.");
    let expected = vec![
        placed(1, Kind::Paragraph, "Opening day."),
        placed(1, Kind::Paragraph, "The date is in the chronicle."),
        placed(1, Kind::Paragraph, "Closing day."),
        placed(1, Kind::Paragraph, "The hour is in the ledger."),
        placed(1, Kind::Paragraph, "After"),
    ];
    assert_eq!(with_notes(&body, &footnotes, &endnotes)?, expected);
    Ok(())
}

#[test]
fn word_notes_stand_on_the_page_where_their_paragraph_ends() -> Tested<()> {
    let body = format!(
        "<w:p><w:r><w:t>Start</w:t></w:r>{}<w:r><w:lastRenderedPageBreak/><w:t>end</w:t></w:r></w:p>{}",
        reference("footnote", "1"),
        paragraph("Next"),
    );
    let expected = vec![
        placed(1, Kind::Paragraph, "Start"),
        placed(2, Kind::Paragraph, "end"),
        placed(2, Kind::Paragraph, "Note"),
        placed(2, Kind::Paragraph, "Next"),
    ];
    assert_eq!(with_notes(&body, &note("footnote", "1", "Note"), "")?, expected);
    Ok(())
}

#[test]
fn word_references_repeat_or_lead_nowhere() -> Tested<()> {
    let hidden = "<w:r><w:rPr><w:vanish/></w:rPr><w:footnoteReference w:id=\"1\"/></w:r>";
    let references = [
        reference("footnote", "1"),
        reference("footnote", "1"),
        reference("footnote", "9"),
        reference("footnote", "0"),
        reference("footnote", "-2"),
        "<w:r><w:footnoteReference/></w:r>".to_owned(),
        hidden.to_owned(),
    ]
    .concat();
    let body = noted("Twice.", &references);
    let footnotes = format!("{SEPARATORS}{}", note("footnote", "1", "Repeated"));
    let expected = vec![
        placed(1, Kind::Paragraph, "Twice."),
        placed(1, Kind::Paragraph, "Repeated"),
        placed(1, Kind::Paragraph, "Repeated"),
    ];
    assert_eq!(with_notes(&body, &footnotes, "")?, expected);
    Ok(())
}

#[test]
fn word_notes_referenced_in_a_table_follow_the_table() -> Tested<()> {
    let cell = |text: &str, references: &str| format!("<w:tc>{}</w:tc>", noted(text, references));
    let nested = format!("<w:tc><w:tbl><w:tr>{}</w:tr></w:tbl></w:tc>", cell("Inner", &reference("footnote", "2")));
    let body = format!(
        "<w:tbl><w:tr>{}{}{nested}</w:tr></w:tbl>{}",
        cell("Name", &reference("footnote", "1")),
        cell("Count", ""),
        paragraph("After"),
    );
    let footnotes =
        [note("footnote", "1", "Named in a cell"), note("footnote", "2", "Named in a nested cell")].concat();
    let expected = vec![
        placed(1, Kind::Table, "| Name | Count | Inner |\n| --- | --- | --- |"),
        placed(1, Kind::Paragraph, "Named in a cell"),
        placed(1, Kind::Paragraph, "Named in a nested cell"),
        placed(1, Kind::Paragraph, "After"),
    ];
    assert_eq!(with_notes(&body, &footnotes, "")?, expected);
    Ok(())
}

#[test]
fn word_notes_hold_tables_but_follow_no_references_of_their_own() -> Tested<()> {
    let inner = format!(
        "<w:footnote w:id=\"2\" w:type=\"normal\"><w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>{}</w:footnote>",
        paragraph("Tabled"),
        noted("Referring", &reference("footnote", "3")),
    );
    let footnotes = format!("{inner}{}", note("footnote", "3", "Never reached"));
    let body = noted("Text", &reference("footnote", "2"));
    let expected = vec![
        placed(1, Kind::Paragraph, "Text"),
        placed(1, Kind::Table, "| Tabled |\n| --- |"),
        placed(1, Kind::Paragraph, "Referring"),
    ];
    assert_eq!(with_notes(&body, &footnotes, "")?, expected);
    Ok(())
}

#[test]
fn word_notes_are_found_through_relationships() -> Tested<()> {
    let body = noted("Text", &reference("footnote", "1"));
    let footnotes = notes("footnote", &note("footnote", "1", "Elsewhere"));
    let moved = Docx::new(&body).linked("footnotes", "notes/foot.xml", &footnotes).zipped()?;
    let expected = vec![placed(1, Kind::Paragraph, "Text"), placed(1, Kind::Paragraph, "Elsewhere")];
    assert_eq!(convert("plan.docx", moved)?, expected);
    let unlinked = Docx::new(&body).with("word/footnotes.xml", &footnotes).zipped()?;
    let missing = Docx::new(&body).link("footnotes", "footnotes.xml").zipped()?;
    let alone = vec![placed(1, Kind::Paragraph, "Text")];
    assert_eq!(convert("plan.docx", unlinked)?, alone);
    assert_eq!(convert("plan.docx", missing)?, alone);
    Ok(())
}

#[test]
fn word_notes_without_an_id_are_passed_over_and_repeated_ids_refused() -> Tested<()> {
    let body = noted("Text", &reference("footnote", "1"));
    let unnamed =
        format!("<w:footnote><w:p><w:r><w:t>Unnamed</w:t></w:r></w:p></w:footnote>{}", note("footnote", "1", "Named"));
    let expected = vec![placed(1, Kind::Paragraph, "Text"), placed(1, Kind::Paragraph, "Named")];
    assert_eq!(with_notes(&body, &unnamed, "<w:sectPr/>")?, expected);
    let twice = [note("footnote", "1", "One"), note("footnote", "1", "Two")].concat();
    let refusal = with_notes(&body, &twice, "").err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the file names the note `1` twice");
    Ok(())
}

#[test]
fn word_note_collections_beyond_the_limit_are_refused() -> Tested<()> {
    let many = |count: usize| joined(0..count, |id| format!("<w:endnote w:id=\"{id}\"/>"));
    let body = noted("Text", &reference("endnote", "1"));
    assert_eq!(with_notes(&body, "", &many(65_536))?, vec![placed(1, Kind::Paragraph, "Text")]);
    let refusal = with_notes(&body, "", &many(65_537)).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the file holds more notes than the converter reads");
    Ok(())
}

#[test]
fn a_mark_of_a_new_page_inside_a_note_turns_no_page() -> Tested<()> {
    let mark = "<w:lastRenderedPageBreak/>";
    let next = format!("<w:p><w:r>{mark}<w:t>Next</w:t></w:r></w:p>");
    let small = format!("<w:footnote w:id=\"1\"><w:p><w:r>{mark}<w:t>Small print</w:t></w:r></w:p></w:footnote>");
    let body = format!("{}{next}", noted("Opening day.", &reference("footnote", "1")));
    let expected = [(1, "Opening day."), (1, "Small print"), (2, "Next")];
    assert_eq!(with_notes(&body, &small, "")?, expected.map(|(page, text)| placed(page, Kind::Paragraph, text)));
    Ok(())
}
