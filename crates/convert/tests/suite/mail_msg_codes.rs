use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, Msg, SUBJECT, number};
use crate::office::Tested;

const MESSAGE_PAGE: u16 = 0x3FFD;
const MESSAGE_LOCALE: u16 = 0x3FF1;
const WEB_PAGE: u16 = 0x3FDE;
const ASCII_BELOW_PAGES: [u32; 6] = [852, 857, 28593, 28596, 28598, 38598];

fn subject_only(subject: &str) -> Vec<Readout> {
    vec![letter("", vec![field("subject", subject)], vec![piece(Kind::Heading(1), subject)])]
}

fn body_only(text: &str) -> Vec<Readout> {
    vec![letter("", Vec::new(), vec![paragraph(text)])]
}

fn answer(msg: Msg) -> Tested<Result<Vec<Readout>, String>> {
    Ok(read_outlook(msg.build()?).map_err(|refusal| refusal.to_string()))
}

fn subjected(page: u32, bytes: &[u8]) -> Msg {
    bare(&[number(MESSAGE_PAGE, u64::from(page))]).narrow("", SUBJECT, bytes)
}

#[test]
fn a_utf8_web_body_without_its_own_page_is_read_as_utf8_whatever_the_locale_says() -> Tested<()> {
    let page = "<meta charset=utf-8><p>Café</p>".as_bytes();
    let msg = bare(&[number(MESSAGE_LOCALE, 0x0409)]).binary("", BODY_HTML, page);
    assert_eq!(answer(msg)?, Ok(body_only("Café")));
    Ok(())
}

#[test]
fn an_eight_bit_web_body_under_the_utf16_message_page_is_read_as_its_bytes_say() -> Tested<()> {
    let msg = bare(&[number(MESSAGE_PAGE, 1200)]).binary("", BODY_HTML, "<p>Café pier</p>".as_bytes());
    assert_eq!(answer(msg)?, Ok(body_only("Café pier")));
    Ok(())
}

#[test]
fn ascii_text_is_read_under_a_page_that_is_ascii_below_0x80() -> Tested<()> {
    let mut answers = Vec::new();
    for page in ASCII_BELOW_PAGES {
        answers.push((page, answer(subjected(page, b"Harbor plan"))?));
    }
    let expected = ASCII_BELOW_PAGES.map(|page| (page, Ok(subject_only("Harbor plan"))));
    assert_eq!(answers, expected);
    Ok(())
}

#[test]
fn an_english_web_body_in_the_hebrew_iso_page_is_read() -> Tested<()> {
    let msg = bare(&[number(WEB_PAGE, 28598)]).binary("", BODY_HTML, b"<p>All English.</p>");
    assert_eq!(answer(msg)?, Ok(body_only("All English.")));
    Ok(())
}

#[test]
fn a_high_byte_under_such_a_page_is_refused_with_the_page_named() -> Tested<()> {
    let mut answers = Vec::new();
    for page in ASCII_BELOW_PAGES {
        answers.push(answer(subjected(page, b"Caf\x80"))?);
    }
    let expected = ASCII_BELOW_PAGES.map(|page| Err(format!("is written in the code page {page}, which is not read")));
    assert_eq!(answers, expected);
    Ok(())
}

#[test]
fn a_byte_that_a_code_page_leaves_undefined_becomes_the_replacement_mark() -> Tested<()> {
    let cases: [(u32, u8); 5] = [(874, 0xDB), (1253, 0xD2), (1255, 0xD9), (1252, 0x81), (1257, 0xA1)];
    let mut answers = Vec::new();
    for (page, byte) in cases {
        answers.push((page, answer(subjected(page, &[b'A', byte, b'B']))?));
    }
    let expected = cases.map(|(page, _)| (page, Ok(subject_only("A\u{fffd}B"))));
    assert_eq!(answers, expected);
    Ok(())
}
