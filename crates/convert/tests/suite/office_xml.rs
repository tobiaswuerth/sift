use std::fmt::Write as _;

use sift_core::text::Kind;

use crate::office::{Docx, Tested, convert, document, placed, word};

#[test]
fn xml_cdata_and_references_are_read() -> Tested<()> {
    let body = "<w:p><w:r><w:t><![CDATA[Harbor <&>]]>&#65;&quot;Q&quot; &apos;S&apos;</w:t></w:r></w:p>";
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![placed(1, Kind::Paragraph, "Harbor <&>A\"Q\" 'S'")]);
    Ok(())
}

#[test]
fn xml_too_many_attributes_are_refused() -> Tested<()> {
    let mut paragraph = String::from("<w:p");
    for index in 0..257 {
        write!(&mut paragraph, " a{index}=\"x\"")?;
    }
    paragraph.push_str("><w:r><w:t>Too many</w:t></w:r></w:p>");
    let refusal = convert("plan.docx", word(&paragraph)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more attributes"), "{refusal}");
    Ok(())
}

#[test]
fn xml_deep_nesting_is_refused() -> Tested<()> {
    let body = format!("<w:p>{}x{}</w:p>", "<w:r>".repeat(260), "</w:r>".repeat(260));
    let refusal = convert("plan.docx", word(&body)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("nests deeper"), "{refusal}");
    Ok(())
}

#[test]
fn xml_parts_without_an_element_are_refused_and_text_before_the_root_is_passed_over() -> Tested<()> {
    let empty = Docx::at("word/document.xml", "").zipped()?;
    let refusal = convert("plan.docx", empty).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the XML holds no element");
    let led = format!("stray{}", document("<w:p><w:r><w:t>Kept</w:t></w:r></w:p>"));
    let blocks = convert("plan.docx", Docx::at("word/document.xml", &led).zipped()?)?;
    assert_eq!(blocks, vec![placed(1, Kind::Paragraph, "Kept")]);
    Ok(())
}

#[test]
fn xml_that_ends_inside_an_element_is_refused() -> Tested<()> {
    let whole = document("<w:p><w:r><w:t>Cut</w:t></w:r></w:p>");
    let cut = whole.strip_suffix("</w:body></w:document>").ok_or("the closing tags")?;
    let refusal = convert("plan.docx", Docx::at("word/document.xml", cut).zipped()?).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the XML ends inside an element");
    Ok(())
}
