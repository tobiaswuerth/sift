use crate::office::{Tested, convert, deck, shown, word};
use crate::powerpoint::{cell, table};

#[test]
fn word_pieces_beyond_the_limit_are_refused() -> Tested<()> {
    let body = "<w:p><w:r><w:t>a</w:t></w:r></w:p>".repeat(262_145);
    let refusal = convert("plan.docx", word(&body)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more blocks"), "{refusal}");
    Ok(())
}

#[test]
fn word_text_beyond_the_limit_is_refused() -> Tested<()> {
    let long = format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", "a".repeat(1 << 20));
    let kept = convert("plan.docx", word(&long.repeat(64))?)?;
    assert_eq!(kept.iter().map(|piece| piece.text.len()).sum::<usize>(), 64 << 20);
    let refusal = convert("plan.docx", word(&long.repeat(65))?).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the file holds more text than the converter returns");
    Ok(())
}

#[test]
fn powerpoint_appended_pieces_beyond_the_limit_are_refused() -> Tested<()> {
    let lines = |text: &str, count: usize| {
        format!(
            "<p:sp><p:txBody>{}</p:txBody></p:sp>",
            format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>").repeat(count)
        )
    };
    let bytes = deck(&[shown(&lines("a", 262_144)), shown(&lines("b", 1))])?;
    let refusal = convert("talk.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more blocks"), "{refusal}");
    Ok(())
}

#[test]
fn a_table_with_too_many_columns_is_refused() -> Tested<()> {
    let cells = "<a:tc></a:tc>".repeat(16_385);
    let body = table(&format!("<a:tr>{cells}</a:tr>"));
    let refusal = convert("talk.pptx", deck(&[shown(&body)])?).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "a table holds more columns than the converter reads");
    Ok(())
}

#[test]
fn table_spans_must_be_positive_numbers() -> Tested<()> {
    for span in ["wide", "0"] {
        let cell = format!("<a:tc gridSpan=\"{span}\"><a:txBody><a:p/></a:txBody></a:tc>");
        let body = table(&format!("<a:tr>{cell}</a:tr>"));
        let refusal = convert("talk.pptx", deck(&[shown(&body)])?).err().ok_or("a refusal")?;
        assert!(refusal.to_string().contains("span"), "{span}: {refusal}");
    }
    Ok(())
}

#[test]
fn rows_that_a_merged_cell_keeps_together_are_refused_once_they_hold_too_much_text() -> Tested<()> {
    let long = cell(&"a".repeat(1 << 20));
    let tall = long.replace("<a:tc>", "<a:tc rowSpan=\"100\">");
    let unreadable = "<a:tr><a:tc gridSpan=\"0\"/></a:tr>";
    let refusal = |below: usize| {
        let rows = format!("<a:tr>{tall}</a:tr>{}{unreadable}", format!("<a:tr>{long}</a:tr>").repeat(below));
        Tested::Ok(convert("talk.pptx", deck(&[shown(&table(&rows))])?).err().ok_or("a refusal")?.to_string())
    };
    assert_eq!(refusal(64)?, "the file holds more text than the converter returns");
    let read_on = "a table names the span `0`, which the converter cannot read: a span runs from 1 to 16384";
    assert_eq!(refusal(63)?, read_on);
    Ok(())
}
