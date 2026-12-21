use std::fmt::Write as _;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Files, Tested, convert, document, word};

fn at(page: u32, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Page(page)), marked: false }
}

#[test]
fn xml_cdata_and_references_are_read() -> Tested<()> {
    let body = "<w:p><w:r><w:t><![CDATA[Harbor <&>]]>&#65;&quot;Q&quot; &apos;S&apos;</w:t></w:r></w:p>";
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Harbor <&>A\"Q\" 'S'")]);
    Ok(())
}

#[test]
fn xml_too_many_attributes_are_refused() -> Tested<()> {
    let mut paragraph = String::from("<w:p");
    for index in 0..65 {
        write!(&mut paragraph, " a{index}=\"x\"")?;
    }
    paragraph.push_str("><w:r><w:t>Too many</w:t></w:r></w:p>");
    let bytes = Files::new().with("word/document.xml", &document(&paragraph)).zipped()?;
    let refusal = convert("plan.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more attributes"), "{refusal}");
    Ok(())
}

#[test]
fn xml_deep_nesting_is_refused() -> Tested<()> {
    let body = format!("{}x{}", "<w:r>".repeat(260), "</w:r>".repeat(260));
    let bytes = Files::new().with("word/document.xml", &document(&body)).zipped()?;
    let refusal = convert("plan.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("nests deeper"), "{refusal}");
    Ok(())
}
