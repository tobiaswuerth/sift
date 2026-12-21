use crate::office::{Files, SLIDE_OPEN, Tested, convert, document, presentation_rels, presentation_xml};

const MOST_ENTRIES: usize = 4097;
const MOST_UNPACKED: usize = 32 << 20;

#[test]
fn an_archive_with_too_many_entries_is_refused() -> Tested<()> {
    let mut files = Files::new();
    for index in 0..MOST_ENTRIES {
        let name = format!("entry{index}");
        files = files.with(&name, "");
    }
    let bytes = files.zipped()?;
    let refusal = convert("many.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more than"), "{refusal}");
    Ok(())
}

fn duplicate_name(mut bytes: Vec<u8>) -> Vec<u8> {
    let from = b"document.xmX";
    let to = b"document.xml";
    let mut at = 0_usize;
    while let Some(found) =
        bytes.get(at..).and_then(|rest| rest.windows(from.len()).position(|part| part == from.as_slice()))
    {
        let start = at.saturating_add(found);
        if let Some(part) = bytes.get_mut(start..start.saturating_add(from.len())) {
            part.copy_from_slice(to);
        }
        at = start.saturating_add(from.len());
    }
    bytes
}

#[test]
fn an_archive_with_duplicate_names_is_refused() -> Tested<()> {
    let bytes = Files::new()
        .with("word/document.xml", &document("<w:p><w:r><w:t>One</w:t></w:r></w:p>"))
        .with("word/document.xmX", &document("<w:p><w:r><w:t>Two</w:t></w:r></w:p>"))
        .zipped()?;
    let refusal = convert("twice.docx", duplicate_name(bytes)).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("twice"), "{refusal}");
    Ok(())
}

#[test]
fn an_archive_with_a_rooted_entry_is_refused() -> Tested<()> {
    let bytes = Files::new()
        .with("/outside.xml", "<x/>")
        .with("word/document.xml", &document("<w:p><w:r><w:t>One</w:t></w:r></w:p>"))
        .zipped()?;
    let refusal = convert("rooted.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("outside"), "{refusal}");
    Ok(())
}

#[test]
fn an_archive_with_a_null_in_an_entry_name_is_refused() -> Tested<()> {
    let bytes = Files::new().with("word/docu\0ment.xml", &document("<w:p><w:r><w:t>One</w:t></w:r></w:p>")).zipped()?;
    let refusal = convert("null.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("outside"), "{refusal}");
    Ok(())
}

#[test]
fn an_archive_read_beyond_the_shared_limit_is_refused() -> Tested<()> {
    let prefix = format!("{SLIDE_OPEN}><p:cSld><p:spTree>");
    let suffix = "</p:spTree></p:cSld></p:sld>";
    let padding =
        MOST_UNPACKED.checked_sub(prefix.len().saturating_add(suffix.len())).ok_or("the slide wrapper is too large")?;
    let slide = format!("{prefix}{}{suffix}", " ".repeat(padding));
    let bytes = Files::new()
        .with("ppt/presentation.xml", &presentation_xml(1))
        .with("ppt/_rels/presentation.xml.rels", &presentation_rels(1))
        .with("ppt/slides/slide1.xml", &slide)
        .zipped()?;
    let refusal = convert("huge.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("beyond the size limit"), "{refusal}");
    Ok(())
}
