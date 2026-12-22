use crate::html_text::prose;
use crate::office::{Files, Tested};
use crate::open_kit::{content, refusal_of, text_document, words};

const LOCKED: &str = "is protected by a password: save it without one";
const MANIFEST: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
    "<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\">",
    "<manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>",
    "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\">ENCRYPTION",
    "</manifest:file-entry></manifest:manifest>",
);
const ENCRYPTION: &str = concat!(
    "<manifest:encryption-data manifest:checksum-type=\"SHA1/1K\" manifest:checksum=\"AAAA\">",
    "<manifest:algorithm manifest:algorithm-name=\"Blowfish CFB\" manifest:initialisation-vector=\"AAAA\"/>",
    "</manifest:encryption-data>",
);

#[test]
fn bytes_of_a_picture_and_a_script_inside_a_paragraph_are_no_text() -> Tested<()> {
    let picture =
        "<draw:frame><draw:image><office:binary-data>QUJDREVGR0g=</office:binary-data></draw:image></draw:frame>";
    let inner = words(&format!("Seen{picture} and<text:script>hidden()</text:script> read"));
    assert_eq!(text_document("", &inner)?, vec![prose("Seen and read")]);
    Ok(())
}

#[test]
fn a_file_protected_by_a_password_is_refused_with_the_password_sentence() -> Tested<()> {
    let manifest = MANIFEST.replace("ENCRYPTION", ENCRYPTION);
    let sealed =
        Files::new().with("META-INF/manifest.xml", &manifest).with("content.xml", "\u{1}\u{2}not xml").zipped()?;
    assert_eq!(refusal_of("locked.odt", sealed)?, LOCKED);
    assert_eq!(
        refusal_of(
            "locked.ods",
            Files::new().with("META-INF/manifest.xml", &manifest).with("content.xml", "x").zipped()?
        )?,
        LOCKED
    );
    Ok(())
}

#[test]
fn a_manifest_without_encryption_leaves_the_file_to_be_read() -> Tested<()> {
    let manifest = MANIFEST.replace("ENCRYPTION", "");
    let open = Files::new()
        .with("META-INF/manifest.xml", &manifest)
        .with("content.xml", &content("", &format!("<office:text>{}</office:text>", words("plain"))))
        .zipped()?;
    assert_eq!(crate::office::convert("open.odt", open)?, vec![prose("plain")]);
    Ok(())
}
