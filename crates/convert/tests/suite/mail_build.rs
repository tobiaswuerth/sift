use sift_core::fields::FieldValue;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::{Body, Readout};

use crate::office::{Tested, joined, read_sent};

pub(crate) const MARA: &str = "Mara Quill <mara@example.org>";
pub(crate) const TOMAS: &str = "Tomas Reed <tomas@example.com>";
pub(crate) const SENT_HEADER: &str = "Tue, 10 Mar 2026 09:30:00 +0000";
pub(crate) const STANDARD_HEAD: [(&str, &str); 4] =
    [("From", MARA), ("To", TOMAS), ("Subject", "Harbor plan"), ("Date", SENT_HEADER)];
pub(crate) const HEADER_PARAGRAPH: &str =
    "From: Mara Quill <mara@example.org>\nTo: Tomas Reed <tomas@example.com>\nDate: 2026-03-10T09:30:00 (UTC)";
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const LINE: usize = 76;

pub(crate) fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

pub(crate) fn piece(kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: None, marked: false }
}

pub(crate) fn paragraph(text: &str) -> Piece {
    piece(Kind::Paragraph, text)
}

pub(crate) fn letter(name: &str, fields: Vec<FieldValue>, pieces: Vec<Piece>) -> Readout {
    Readout { name: name.to_owned(), fields, body: Body::Blocks(pieces), to_read: Vec::new(), source: None }
}

pub(crate) fn standard_fields() -> Vec<FieldValue> {
    vec![
        field("subject", "Harbor plan"),
        field("date", "2026-03-10T09:30:00"),
        field("from", "mara@example.org"),
        field("to", "tomas@example.com"),
    ]
}

pub(crate) fn standard_head() -> Vec<Piece> {
    vec![piece(Kind::Heading(1), "Harbor plan"), paragraph(HEADER_PARAGRAPH)]
}

pub(crate) fn standard(name: &str, rest: Vec<Piece>) -> Readout {
    letter(name, standard_fields(), [standard_head(), rest].concat())
}

pub(crate) fn under(prefix: &str, readouts: Vec<Readout>) -> Vec<Readout> {
    let renamed = |readout: Readout| {
        let name = if readout.name.is_empty() { prefix.to_owned() } else { format!("{prefix}/{}", readout.name) };
        Readout { name, ..readout }
    };
    readouts.into_iter().map(renamed).collect()
}

pub(crate) fn headed<'a>(extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let kept = STANDARD_HEAD.iter().filter(|(name, _)| !extra.iter().any(|(other, _)| other == name));
    kept.chain(extra.iter()).copied().collect()
}

pub(crate) fn noted_page(what: &str, page: u32) -> Piece {
    paragraph(&format!(
        "The {what} of this message is written in the code page {page}, which is not read: open the message in a mail \
         program to read it"
    ))
}

pub(crate) fn eml(headers: &[(&str, &str)], body: &str) -> Vec<u8> {
    let head = joined(headers, |(name, value)| format!("{name}: {value}\r\n"));
    format!("{head}\r\n{body}").into_bytes()
}

pub(crate) fn read_mail(bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent("note.eml", Sent::Bytes(bytes))
}

pub(crate) fn read_outlook(bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent("note.msg", Sent::Bytes(bytes))
}

pub(crate) fn mixed(boundary: &str, headers: &[(&str, &str)], body: &str, parts: &[String]) -> Vec<u8> {
    let kind = format!("multipart/mixed; boundary=\"{boundary}\"");
    let all = [headers, &[("Content-Type", kind.as_str())]].concat();
    let first = format!("--{boundary}\r\nContent-Type: text/plain\r\n\r\n{body}\r\n");
    let rest = joined(parts, |part| format!("--{boundary}\r\n{part}"));
    eml(&all, &format!("{first}{rest}--{boundary}--\r\n"))
}

pub(crate) fn attached(name: &str, kind: &str, bytes: &[u8]) -> String {
    format!(
        "Content-Type: {kind}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        base64(bytes)
    )
}

pub(crate) fn inlined(name: &str, kind: &str, bytes: &[u8]) -> String {
    attached(name, kind, bytes).replace("Disposition: attachment", "Disposition: inline")
}

pub(crate) fn unnamed(kind: &str, bytes: &[u8]) -> String {
    format!(
        "Content-Type: {kind}\r\nContent-Disposition: attachment\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        base64(bytes)
    )
}

pub(crate) fn forwarded(name: Option<&str>, inner: &[u8]) -> String {
    let disposition =
        name.map_or_else(String::new, |name| format!("Content-Disposition: attachment; filename=\"{name}\"\r\n"));
    format!("Content-Type: message/rfc822\r\n{disposition}\r\n{}\r\n", String::from_utf8_lossy(inner))
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let padded = chunk.iter().copied().chain([0_u8; 3]).take(3);
        let word = padded.fold(0_u32, |word, byte| word.checked_shl(8).unwrap_or(0) | u32::from(byte));
        for (at, shift) in [18_u32, 12, 6, 0].into_iter().enumerate() {
            text.push(if at <= chunk.len() { symbol(word, shift) } else { '=' });
        }
    }
    let characters: Vec<char> = text.chars().collect();
    let lines: Vec<String> = characters.chunks(LINE).map(|line| line.iter().collect()).collect();
    lines.join("\r\n")
}

fn symbol(word: u32, shift: u32) -> char {
    let index = word.checked_shr(shift).map_or(0, |value| value & 0x3f);
    ALPHABET.get(usize::try_from(index).unwrap_or(0)).map_or('=', |byte| char::from(*byte))
}

#[test]
fn the_test_encoder_writes_the_padded_base64_of_the_standard() {
    let encoded: Vec<String> =
        ["", "f", "fo", "foo", "foob", "fooba", "foobar"].map(|text| base64(text.as_bytes())).into();
    assert_eq!(encoded, ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg==", "Zm9vYmE=", "Zm9vYmFy"]);
}
