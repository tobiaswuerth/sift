use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;
use sift_testkit::seeded::Seeded;

use crate::html_text::{block, prose};
use crate::mail_build::{attached, base64, eml, mixed};
use crate::mail_hostile::violations;
use crate::office::{Tested, convert, joined, read_sent};

const UNREAD: &str = "is not a saved web page that can be read";
const HTML: &str = "text/html; charset=utf-8";
const DEPTH: usize = 100_000;

fn part(kind: &str, encoding: &str, body: &str) -> String {
    format!("Content-Type: {kind}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n{body}\r\n")
}

fn related(parts: &[String]) -> Vec<u8> {
    let body = joined(parts, |held| format!("--edge\r\n{held}"));
    let head = [("From", "<Saved by a browser>"), ("Content-Type", "multipart/related; boundary=\"edge\"")];
    eml(&head, &format!("{body}--edge--\r\n"))
}

fn alone(kind: &str, encoding: &str, body: &str) -> Vec<u8> {
    eml(&[("Content-Type", kind), ("Content-Transfer-Encoding", encoding)], body)
}

fn saved(bytes: Vec<u8>) -> Tested<Vec<Piece>> {
    convert("page.mhtml", bytes)
}

#[test]
fn a_saved_page_is_read_as_a_web_page() -> Tested<()> {
    let html = concat!(
        "<html><head><style>p{}</style></head><body><h1>Harbor</h1><p>Ferries leave.</p><h2>Gear</h2>",
        "<ul><li>Rope</li><li>Lantern</li></ul><table><tr><th>Pier</th><th>Boat</th></tr><tr><td>One</td><td>Tern</td></tr></table>",
        "</body></html>",
    );
    let expected = [
        block(Kind::Heading(1), "Harbor"),
        prose("Ferries leave."),
        block(Kind::Heading(2), "Gear"),
        block(Kind::Item, "Rope"),
        block(Kind::Item, "Lantern"),
        block(Kind::Table, "| Pier | Boat |\n| --- | --- |\n| One | Tern |"),
    ];
    assert_eq!(saved(alone(HTML, "8bit", html))?, expected);
    Ok(())
}

#[test]
fn pictures_and_style_sheets_beside_the_page_give_nothing() -> Tested<()> {
    let parts = [
        part(HTML, "7bit", "<p>Ferries <img src=\"cid:pier\"> leave.</p>"),
        part("image/png", "base64", "iVBORw0KGgo="),
        part("text/css", "7bit", "p { color: navy }"),
    ];
    assert_eq!(saved(related(&parts))?, [prose("Ferries leave.")]);
    Ok(())
}

#[test]
fn only_the_first_web_page_of_a_related_set_is_read_as_its_root() -> Tested<()> {
    let parts = [part(HTML, "7bit", "<p>Main page.</p>"), part(HTML, "7bit", "<p>Framed page.</p>")];
    assert_eq!(saved(related(&parts))?, [prose("Main page.")]);
    Ok(())
}

#[test]
fn a_quoted_printable_page_is_decoded() -> Tested<()> {
    let body = "<p class=3D\"a\">Caf=C3=A9 by the har=\r\nbor</p>";
    let parts = [part(HTML, "quoted-printable", body)];
    assert_eq!(saved(related(&parts))?, [prose("Caf\u{e9} by the harbor")]);
    Ok(())
}

#[test]
fn a_base64_page_is_decoded() -> Tested<()> {
    let body = base64("<h3>Tides</h3><p>Caf\u{e9}</p>".as_bytes());
    let expected = [block(Kind::Heading(3), "Tides"), prose("Caf\u{e9}")];
    assert_eq!(saved(related(&[part(HTML, "base64", &body)]))?, expected);
    Ok(())
}

#[test]
fn a_page_in_windows_1252_is_read_in_its_charset() -> Tested<()> {
    let parts = [part("text/html; charset=windows-1252", "quoted-printable", "<p>=80 5 f=FCr =93Ada=94</p>")];
    assert_eq!(saved(related(&parts))?, [prose("\u{20ac} 5 f\u{fc}r \u{201c}Ada\u{201d}")]);
    Ok(())
}

#[test]
fn a_message_with_only_plain_text_gives_its_paragraphs() -> Tested<()> {
    let bytes = eml(&[("Subject", "Harbor")], "Ferries leave.\r\n\r\n<b>at dawn</b>\r\n");
    assert_eq!(saved(bytes)?, [prose("Ferries leave."), prose("<b>at dawn</b>")]);
    Ok(())
}

#[test]
fn a_page_a_picture_and_a_text_are_read_in_order_and_the_picture_gives_nothing() -> Tested<()> {
    let parts = [
        part(HTML, "7bit", "<p>one</p>"),
        "Content-Type: image/png\r\nContent-Disposition: inline\r\n\r\nabc\r\n".to_owned(),
        part("text/plain", "7bit", "tail"),
        attached("notes.txt", "text/plain", b"Not of the page.\n"),
    ];
    let body = joined(&parts, |held| format!("--edge\r\n{held}"));
    let bytes = eml(&[("Content-Type", "multipart/mixed; boundary=\"edge\"")], &format!("{body}--edge--\r\n"));
    assert_eq!(saved(bytes)?, [prose("one"), prose("tail")]);
    Ok(())
}

#[test]
fn headers_alone_and_a_lone_picture_give_no_blocks() -> Tested<()> {
    let read = [saved(eml(&[("Subject", "Harbor")], ""))?, saved(alone("image/png", "base64", "iVBORw0KGgo="))?];
    assert_eq!(read, [Vec::new(), Vec::new()]);
    Ok(())
}

#[test]
fn a_saved_page_is_read_under_either_extension_in_any_case() -> Tested<()> {
    for name in ["a.mhtml", "a.mht", "A.MHT", "a.Mhtml"] {
        assert_eq!(convert(name, alone(HTML, "7bit", "<p>Pier</p>"))?, [prose("Pier")], "{name}");
    }
    Ok(())
}

#[test]
fn what_is_no_message_is_refused() -> Tested<()> {
    let cases: [&[u8]; 4] = [
        b"",
        b"just words",
        b"\x00\x01\x02 no header at all \xFF\xFE",
        b"<html><body><p>bare markup without a header</p></body></html>",
    ];
    for bytes in cases {
        let refusal = saved(bytes.to_vec()).err().ok_or("a refusal")?;
        assert_eq!(refusal.to_string(), UNREAD, "{bytes:?}");
    }
    Ok(())
}

fn read_page(bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent("page.mhtml", Sent::Bytes(bytes))
}

fn answered(bytes: Vec<u8>) -> bool {
    match read_page(bytes) {
        Ok(readouts) => readouts.len() == 1,
        Err(reason) => !reason.to_string().is_empty(),
    }
}

#[test]
fn hostile_saved_pages_are_read_or_refused() {
    let parts = [
        part(HTML, "quoted-printable", "<h1>Harbor</h1><table><tr><td>Caf=C3=A9</td></tr></table>"),
        part("image/png", "base64", "iVBORw0KGgo="),
        part("text/html; charset=windows-1252", "base64", &base64(b"<ul><li>Rope</li></ul>")),
    ];
    let mut random = Seeded::new(0x6d68_0401);
    let found = violations(&mut random, &related(&parts), read_page);
    let nested = mixed("inner", &[], "words", &[]);
    let deep = [
        alone(HTML, "8bit", &"<div>".repeat(DEPTH)),
        alone(HTML, "8bit", &"<table><tr><td>".repeat(DEPTH)),
        alone(
            "multipart/related; boundary=\"b\"",
            "7bit",
            &"--b\r\nContent-Type: multipart/related; boundary=\"b\"\r\n\r\n".repeat(1000),
        ),
        [b"Content-Type: message/rfc822\r\n\r\n".repeat(1000), nested].concat(),
    ];
    assert_eq!((found, deep.map(answered)), (Vec::new(), [true; 4]));
}

#[test]
fn a_saved_page_that_names_no_set_is_read_as_utf_8_or_else_as_western() -> Tested<()> {
    assert_eq!(saved(alone("text/html", "quoted-printable", "<p>F=E4hre</p>"))?, [prose("F\u{e4}hre")]);
    assert_eq!(saved(alone("text/html", "quoted-printable", "<p>F=C3=A4hre</p>"))?, [prose("F\u{e4}hre")]);
    Ok(())
}
