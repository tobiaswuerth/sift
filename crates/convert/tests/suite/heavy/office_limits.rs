use crate::office::Tested;
use crate::office::convert;
use crate::office::deck;
use crate::office::shown;
use crate::office::word;

#[test]
fn word_pieces_beyond_the_limit_are_refused() -> Tested<()> {
    let body = "<w:p><w:r><w:t>a</w:t></w:r></w:p>".repeat(262_145);
    let refusal = convert("plan.docx", word(&body)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more blocks"), "{refusal}");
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
