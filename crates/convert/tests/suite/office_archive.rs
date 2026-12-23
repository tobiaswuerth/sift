use crate::office::{Files, RELATION_KINDS, Tested, convert, document, relationships, rooted};

const MOST_ENTRIES: usize = 4097;
const PART_BLANKS: usize = 105;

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
    let link =
        |kind: &str| format!("<Relationship Id=\"{kind}\" Type=\"{RELATION_KINDS}{kind}\" Target=\"document.xml\"/>");
    let links: String = ["styles", "footnotes", "endnotes"].iter().map(|kind| link(kind)).collect();
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("word/document.xml"))
        .with("word/_rels/document.xml.rels", &relationships(&links))
        .stored("word/document.xml", &document(&format!("{}<w:x/>", " ".repeat(1 << 20)).repeat(PART_BLANKS)))
        .zipped()?;
    let refusal = convert("huge.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("beyond the size limit"), "{refusal}");
    Ok(())
}

#[test]
fn an_archive_entry_whose_name_is_no_text_is_no_part_of_the_file() -> Tested<()> {
    let mut bytes = Files::new()
        .with("_rels/.rels", &rooted("word/document.xml"))
        .with("word/document.xml", &document("<w:p><w:r><w:t>Kept</w:t></w:r></w:p>"))
        .with("\u{e9}.xml", "<x/>")
        .zipped()?;
    let written = "\u{e9}".as_bytes();
    let places: Vec<usize> =
        bytes.windows(written.len()).enumerate().filter(|(_, window)| *window == written).map(|(at, _)| at).collect();
    assert_eq!(places.len(), 2);
    for place in places {
        bytes.get_mut(place..place.saturating_add(written.len())).ok_or("the name")?.fill(0xFF);
    }
    let blocks = convert("plan.docx", bytes)?;
    assert_eq!(blocks.iter().map(|block| block.text.as_str()).collect::<Vec<_>>(), ["Kept"]);
    Ok(())
}
