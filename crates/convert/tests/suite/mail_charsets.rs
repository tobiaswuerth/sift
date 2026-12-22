use sift_proto::message::Sent;

use crate::mail_build::eml;
use crate::office::read_sent;

fn outcome(name: &str, bytes: Vec<u8>) -> &'static str {
    if read_sent(name, Sent::Bytes(bytes)).is_ok() { "read" } else { "refused" }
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
fn a_gb2312_text_is_refused_by_the_mail_and_the_saved_page_door() {
    assert_eq!(both_doors("gb2312", b"\xD6\xD0\xCE\xC4"), ["refused", "refused"]);
}

#[test]
fn a_shift_jis_text_is_refused_by_the_mail_and_the_saved_page_door() {
    assert_eq!(both_doors("shift_jis", b"\x93\xFA\x96\x7B"), ["refused", "refused"]);
}

#[test]
fn a_euc_kr_text_is_refused_by_the_mail_and_the_saved_page_door() {
    assert_eq!(both_doors("euc-kr", b"\xC7\xD1\xB1\xDB"), ["refused", "refused"]);
}
