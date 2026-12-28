use sift_proto::converting::Sent;
use sift_proto::readout::Body;

use crate::mail_build::eml;
use crate::office::read_sent;

fn told(name: &str, bytes: Vec<u8>) -> String {
    let told = match read_sent(name, Sent::Bytes(bytes)) {
        Ok(readouts) => readouts.last().map(|readout| match &readout.body {
            Body::Blocks(pieces) => pieces.last().map_or_else(String::new, |piece| piece.text.clone()),
            Body::Refused(why) | Body::Unread(why) => why.clone(),
            Body::Raw(_) => String::new(),
        }),
        Err(refusal) => Some(refusal.to_string()),
    };
    told.unwrap_or_default()
}

fn both_doors(charset: &str, text: &[u8]) -> [String; 2] {
    let plain = format!("text/plain; charset={charset}");
    let web = format!("text/html; charset={charset}");
    let message = [eml(&[("Content-Type", &plain), ("Content-Transfer-Encoding", "8bit")], ""), text.to_vec()].concat();
    let head = eml(&[("Content-Type", &web), ("Content-Transfer-Encoding", "8bit")], "");
    let page = [head, b"<p>".to_vec(), text.to_vec(), b"</p>".to_vec()].concat();
    [told("note.eml", message), told("page.mht", page)]
}

fn unread(charset: &str) -> [String; 2] {
    let named = format!("is written in the character set {charset}, which is not read");
    [
        format!("The text of this message {named}: open the message in a mail program to read it"),
        format!("{named}: save it in UTF-8"),
    ]
}

#[test]
fn a_euc_tw_text_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("euc-tw", b"\xC4\xE3\xC5\xC6"), unread("euc-tw"));
}

#[test]
fn a_korean_text_with_shifted_letters_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("iso-2022-kr", b"\x1B$)C\x0EGQ\x0F"), unread("iso-2022-kr"));
}

#[test]
fn a_johab_text_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("cp1361", b"\xD0\x65\x8B\x69"), unread("cp1361"));
}
