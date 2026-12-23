use sift_proto::message::Sent;
use sift_proto::readout::{Body, Readout};

use crate::mail_build::eml;
use crate::office::read_sent;

fn notes(readout: &Readout) -> bool {
    matches!(&readout.body, Body::Blocks(pieces) if pieces.iter().any(|piece| piece.text.contains(", which is not read")))
}

fn outcome(name: &str, bytes: Vec<u8>) -> &'static str {
    match read_sent(name, Sent::Bytes(bytes)) {
        Ok(readouts) if readouts.iter().any(notes) => "noted",
        Ok(_) => "read",
        Err(_) => "refused",
    }
}

fn both_doors(charset: &str, text: &[u8]) -> [&'static str; 2] {
    let plain = format!("text/plain; charset={charset}");
    let web = format!("text/html; charset={charset}");
    let message = [eml(&[("Content-Type", &plain), ("Content-Transfer-Encoding", "8bit")], ""), text.to_vec()].concat();
    let head = eml(&[("Content-Type", &web), ("Content-Transfer-Encoding", "8bit")], "");
    let page = [head, b"<p>".to_vec(), text.to_vec(), b"</p>".to_vec()].concat();
    [outcome("note.eml", message), outcome("page.mht", page)]
}

#[test]
fn a_euc_tw_text_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("euc-tw", b"\xC4\xE3\xC5\xC6"), ["noted", "refused"]);
}

#[test]
fn a_korean_text_with_shifted_letters_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("iso-2022-kr", b"\x1B$)C\x0EGQ\x0F"), ["noted", "refused"]);
}

#[test]
fn a_johab_text_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("cp1361", b"\xD0\x65\x8B\x69"), ["noted", "refused"]);
}
