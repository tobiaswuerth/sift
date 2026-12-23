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
fn a_gb2312_text_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("gb2312", b"\xD6\xD0\xCE\xC4"), ["noted", "refused"]);
}

#[test]
fn a_shift_jis_text_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("shift_jis", b"\x93\xFA\x96\x7B"), ["noted", "refused"]);
}

#[test]
fn a_euc_kr_text_is_noted_by_the_mail_and_refused_by_the_saved_page_door() {
    assert_eq!(both_doors("euc-kr", b"\xC7\xD1\xB1\xDB"), ["noted", "refused"]);
}
