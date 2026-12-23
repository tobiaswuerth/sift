use crate::html_text::prose;
use crate::office::{Files, Tested, convert};
use crate::open_kit::{body_of, content, grid, line, refusal_of, text_document, words};

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
const OLD_DOCTYPE: &str =
    "<!DOCTYPE manifest:manifest PUBLIC \"-//OpenOffice.org//DTD Manifest 1.0//EN\" \"Manifest.dtd\">";
const LISTED: &str = concat!(
    "<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\">",
    "<manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>",
    "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/>",
);
const LOCKED_MACRO: &str = concat!(
    "<manifest:file-entry manifest:full-path=\"Basic/Standard/Module1.xml\" manifest:media-type=\"text/xml\">",
    "<manifest:encryption-data manifest:checksum-type=\"SHA1/1K\" manifest:checksum=\"AAAA\">",
    "<manifest:algorithm manifest:algorithm-name=\"Blowfish CFB\" manifest:initialisation-vector=\"AAAA\"/>",
    "</manifest:encryption-data></manifest:file-entry>",
);
const LOCKED: &str = "is protected by a password: save it without one";
const MANIFEST_END: &str = "</manifest:manifest>";
const SETTINGS: &str = concat!(
    "<draw:frame><draw:object><office:document><office:settings>",
    "<config:config-item xmlns:config=\"urn:oasis:names:tc:opendocument:xmlns:config:1.0\" ",
    "config:name=\"ShowGrid\">true</config:config-item>",
    "</office:settings></office:document></draw:object></draw:frame>",
);

fn beside(manifest: &str) -> Tested<Vec<u8>> {
    let text = content("", &format!("<office:text>{}</office:text>", words("Harbor plan")));
    Files::new()
        .with("META-INF/manifest.xml", manifest)
        .with("content.xml", &text)
        .with("Basic/Standard/Module1.xml", "\u{1}\u{2}sealed")
        .zipped()
}

fn shown_or_refused(rows: &str, text: &str) -> Tested<Option<usize>> {
    let Ok(read) = convert("ledger.ods", body_of("spreadsheet", "", &grid("Stock", rows))?) else { return Ok(None) };
    Ok(Some(read.iter().map(|piece| piece.text.matches(text).count()).sum()))
}

fn wide(attributes: &str) -> String {
    format!("<table:table-cell {attributes}>{}</table:table-cell>", words("Anchor"))
}

#[test]
fn a_document_whose_manifest_names_its_old_document_type_is_read() -> Tested<()> {
    let manifest = [DECLARATION, OLD_DOCTYPE, LISTED, MANIFEST_END].concat();
    assert_eq!(convert("old.odt", beside(&manifest)?)?, [prose("Harbor plan")]);
    Ok(())
}

#[test]
fn a_document_whose_manifest_is_damaged_is_read_from_its_content() -> Tested<()> {
    let manifest = [DECLARATION, LISTED].concat();
    assert_eq!(convert("cut.odt", beside(&manifest)?)?, [prose("Harbor plan")]);
    Ok(())
}

#[test]
fn a_document_with_a_locked_macro_library_and_an_open_text_is_read() -> Tested<()> {
    let manifest = [DECLARATION, LISTED, LOCKED_MACRO, MANIFEST_END].concat();
    assert_eq!(convert("macros.odt", beside(&manifest)?)?, [prose("Harbor plan")]);
    Ok(())
}

#[test]
fn a_locked_text_is_named_so_beside_an_old_document_type_and_when_the_whole_document_is_wrapped() -> Tested<()> {
    let sealed = |path: &str| LOCKED_MACRO.replace("Basic/Standard/Module1.xml", path);
    let old = [DECLARATION, OLD_DOCTYPE, LISTED, &sealed("content.xml"), MANIFEST_END].concat();
    assert_eq!(refusal_of("old.odt", beside(&old)?)?, LOCKED);
    let wrapped = [DECLARATION, LISTED, &sealed("encrypted-package"), MANIFEST_END].concat();
    let package = Files::new().with("META-INF/manifest.xml", &wrapped).with("encrypted-package", "sealed");
    assert_eq!(refusal_of("wrapped.odt", package.zipped()?)?, LOCKED);
    Ok(())
}

#[test]
fn the_settings_of_an_object_inside_a_paragraph_are_no_text() -> Tested<()> {
    let inner = words(&format!("Seen{SETTINGS} and read"));
    assert_eq!(text_document("", &inner)?, [prose("Seen and read")]);
    Ok(())
}

#[test]
fn a_repeated_cell_that_spans_its_own_copies_loses_none_of_them_in_silence() -> Tested<()> {
    let row = line(&wide("table:number-columns-repeated=\"3\" table:number-columns-spanned=\"2\""));
    let shown = shown_or_refused(&row, "Anchor")?;
    assert_eq!(shown.unwrap_or(3), 3);
    Ok(())
}

#[test]
fn a_repeated_row_that_spans_its_own_copies_loses_none_of_them_in_silence() -> Tested<()> {
    let cells = [wide("table:number-rows-spanned=\"2\""), wide("")].concat();
    let rows = format!("<table:table-row table:number-rows-repeated=\"2\">{cells}</table:table-row>");
    let shown = shown_or_refused(&rows, "Anchor")?;
    assert_eq!(shown.unwrap_or(4), 4);
    Ok(())
}
