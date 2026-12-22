use sift_proto::readout::Readout;

use crate::mail_build::{letter, paragraph, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, Msg, number};
use crate::office::Tested;

const MESSAGE_LOCALE: u16 = 0x3FF1;
const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;

fn body_only(text: &str) -> Vec<Readout> {
    vec![letter("", Vec::new(), vec![paragraph(text)])]
}

fn both_forms(msg: impl Fn() -> Msg, body: &[u8]) -> Tested<[Vec<Readout>; 2]> {
    let binary = read_outlook(msg().binary("", BODY_HTML, body).build()?)?;
    let narrow = read_outlook(msg().narrow("", BODY_HTML, body).build()?)?;
    Ok([binary, narrow])
}

fn twice(text: &str) -> [Vec<Readout>; 2] {
    [body_only(text), body_only(text)]
}

#[test]
fn a_binary_and_a_narrow_web_body_are_read_by_the_page_of_the_web_page() -> Tested<()> {
    let msg = || bare(&[number(WEB_PAGE, 1251), number(MESSAGE_PAGE, 1250)]);
    assert_eq!(both_forms(msg, b"<p>\xCF\xF0\xE8</p>")?, twice("При"));
    Ok(())
}

#[test]
fn a_web_body_without_its_own_page_is_read_by_the_page_of_the_strings() -> Tested<()> {
    for (id, value) in [(MESSAGE_PAGE, 1251), (MESSAGE_LOCALE, 1049)] {
        let msg = || bare(&[number(id, value)]);
        assert_eq!(both_forms(msg, b"<p>\xCF\xF0\xE8</p>")?, twice("При"), "{id}");
    }
    Ok(())
}

#[test]
fn a_web_page_of_zero_leaves_the_page_of_the_strings_to_read_the_body() -> Tested<()> {
    let msg = || bare(&[number(WEB_PAGE, 0), number(MESSAGE_PAGE, 1251)]);
    assert_eq!(both_forms(msg, b"<p>\xCF</p>")?, twice("П"));
    Ok(())
}

#[test]
fn a_web_body_without_any_page_is_read_as_utf8_and_else_as_western() -> Tested<()> {
    let msg = || bare(&[]);
    assert_eq!(both_forms(msg, "<p>Café</p>".as_bytes())?, twice("Café"));
    assert_eq!(both_forms(msg, b"<p>Caf\xE9</p>")?, twice("Café"));
    Ok(())
}

#[test]
fn a_wide_web_body_is_utf16_whatever_the_pages_say() -> Tested<()> {
    let msg = bare(&[number(WEB_PAGE, 1251), number(MESSAGE_PAGE, 1250)]).wide("", BODY_HTML, "<p>Café</p>");
    assert_eq!(read_outlook(msg.build()?)?, body_only("Café"));
    Ok(())
}

#[test]
fn a_byte_order_mark_at_the_start_of_a_utf8_body_is_dropped() -> Tested<()> {
    let msg = || bare(&[number(WEB_PAGE, 65001)]);
    assert_eq!(both_forms(msg, b"\xEF\xBB\xBFHarbour")?, twice("Harbour"));
    Ok(())
}

#[test]
fn a_byte_order_mark_at_the_start_of_a_utf16_body_is_dropped() -> Tested<()> {
    let body: Vec<u8> = "\u{feff}Harbour".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let msg = || bare(&[number(WEB_PAGE, 1200)]);
    assert_eq!(both_forms(msg, &body)?, twice("Harbour"));
    Ok(())
}

#[test]
fn the_ascii_page_marks_each_high_byte_as_unknown() -> Tested<()> {
    let msg = || bare(&[number(WEB_PAGE, 20127)]);
    assert_eq!(both_forms(msg, b"<p>Caf\xC3\xA9 \x80</p>")?, twice("Caf\u{fffd}\u{fffd} \u{fffd}"));
    Ok(())
}
