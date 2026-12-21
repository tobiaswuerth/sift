use crate::office::{Tested, convert, deck, shown, word};
use crate::office_powerpoint::table;

#[test]
fn word_pieces_beyond_the_limit_are_refused() -> Tested<()> {
    let body = "<w:p><w:t>a</w:t></w:p>".repeat(262_145);
    let refusal = convert("plan.docx", word(&body)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more blocks"), "{refusal}");
    Ok(())
}

#[test]
fn powerpoint_appended_pieces_beyond_the_limit_are_refused() -> Tested<()> {
    let first = "<a:p><a:t>a</a:t></a:p>".repeat(262_144);
    let second = "<a:p><a:t>b</a:t></a:p>";
    let bytes = deck(&[shown(&first), shown(second)])?;
    let refusal = convert("talk.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more blocks"), "{refusal}");
    Ok(())
}

#[test]
fn a_table_with_too_many_columns_is_refused() -> Tested<()> {
    let cells = "<a:tc></a:tc>".repeat(1025);
    let body = table(&format!("<a:tr>{cells}</a:tr>"));
    let refusal = convert("talk.pptx", deck(&[shown(&body)])?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more rows or columns"), "{refusal}");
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
