use sift_proto::readout::{Body, Readout};

use crate::mail_build::{attached, eml, headed, mixed, read_mail, standard_fields};
use crate::office::Tested;
use crate::zipped::raw;

const UNKNOWN: char = '\u{fffd}';
const PLAIN_ESCAPE: &str = "~{";
const NOTE: &[u8] = b"Tide table\n";

struct Labelled {
    label: &'static str,
    text: &'static [u8],
}

const OTHER_LABELS: &[Labelled] = &[
    Labelled { label: "x-sjis", text: b"\x93\xFA\x96\x7B" },
    Labelled { label: "cp932", text: b"\x93\xFA\x96\x7B" },
    Labelled { label: "ms_kanji", text: b"\x93\xFA\x96\x7B" },
    Labelled { label: "x-gbk", text: b"\xD6\xD0\xCE\xC4" },
    Labelled { label: "cp936", text: b"\xD6\xD0\xCE\xC4" },
    Labelled { label: "x-euc-jp", text: b"\xC6\xFC\xCB\xDC" },
    Labelled { label: "cp949", text: b"\xC7\xD1\xB1\xDB" },
    Labelled { label: "ks_c_5601", text: b"\xC7\xD1\xB1\xDB" },
    Labelled { label: "euc-tw", text: b"\xC4\xE3\xC5\xC6" },
    Labelled { label: "hz-gb-2312", text: b"~{VPND~}" },
];

fn spoiled(text: &str) -> bool {
    text.contains(UNKNOWN) || text.contains(PLAIN_ESCAPE)
}

fn spoils(readout: &Readout) -> bool {
    let body = match &readout.body {
        Body::Blocks(pieces) => pieces.iter().any(|piece| spoiled(&piece.text)),
        Body::Raw(_) | Body::Refused(_) | Body::Unread(_) => false,
    };
    body || spoiled(&readout.name) || readout.fields.iter().any(|field| spoiled(&field.value))
}

fn garbled(message: Vec<u8>) -> bool {
    read_mail(message).is_ok_and(|readouts| readouts.iter().any(spoils))
}

fn written(kind: &str, text: &[u8]) -> Vec<u8> {
    let head = headed(&[("Content-Type", kind), ("Content-Transfer-Encoding", "8bit")]);
    [eml(&head, ""), text.to_vec()].concat()
}

#[test]
fn a_text_under_another_name_of_an_unread_character_set_is_never_read_as_garbage() {
    let spoils = |held: &&Labelled| garbled(written(&format!("text/plain; charset={}", held.label), held.text));
    let found: Vec<&str> = OTHER_LABELS.iter().filter(spoils).map(|held| held.label).collect();
    assert_eq!(found, Vec::<&str>::new());
}

#[test]
fn a_web_body_that_alone_names_its_unread_character_set_is_never_read_as_garbage() {
    let page = b"<html><head><meta charset=euc-tw></head><body><p>\xC4\xE3\xC5\xC6</p></body></html>";
    assert!(!garbled(written("text/html", page)), "the bytes of the page stand in the text as replacement characters");
}

#[test]
fn a_header_in_an_unread_character_set_is_never_read_as_garbage() {
    let coded = "=?GB2312?B?1tDOxA==?=";
    let party = format!("{coded} <mara@example.org>");
    let named = format!(
        "Content-Type: text/plain\r\nContent-Disposition: attachment; filename=\"{coded}.txt\"\r\n\r\nTide table\r\n"
    );
    let found = [
        garbled(eml(&headed(&[("Subject", coded)]), "Words.\r\n")),
        garbled(eml(&headed(&[("From", &party)]), "Words.\r\n")),
        garbled(mixed("outer", &headed(&[]), "Words.", &[named])),
    ];
    assert_eq!(found, [false; 3]);
}

#[test]
fn one_letter_in_an_unread_character_set_leaves_the_fields_and_the_attachments_to_be_read() -> Tested<()> {
    let head = headed(&[("Content-Type", "multipart/mixed; boundary=\"outer\"")]);
    let opening = b"--outer\r\nContent-Type: text/plain; charset=euc-tw\r\nContent-Transfer-Encoding: 8bit\r\n\r\n";
    let rest = format!("\r\n--outer\r\n{}--outer--\r\n", attached("tides.txt", "text/plain", NOTE));
    let message = [&eml(&head, "")[..], opening, b"It\xA1\xAFs high tide at dawn.", rest.as_bytes()].concat();
    let readouts = read_mail(message)?;
    assert_eq!(readouts.first().map(|own| own.fields.clone()), Some(standard_fields()));
    assert_eq!(readouts.get(1), Some(&raw("tides.txt", NOTE)));
    Ok(())
}
