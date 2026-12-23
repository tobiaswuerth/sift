use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, BODY_RICH, Msg, SUBJECT, number, stored};
use crate::office::Tested;

const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;
const JAPANESE: &[u8] = b"<p>\x93\xFA</p>";

fn answer(msg: Msg) -> Tested<Result<Vec<Readout>, String>> {
    Ok(read_outlook(msg.build()?).map_err(|refusal| refusal.to_string()))
}

fn body_only(text: &str) -> Vec<Readout> {
    vec![letter("", Vec::new(), vec![paragraph(text)])]
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn japanese() -> Msg {
    bare(&[number(WEB_PAGE, 932)]).binary("", BODY_HTML, JAPANESE)
}

fn subject(bytes: &[u8]) -> Tested<Result<Vec<Readout>, String>> {
    answer(bare(&[number(MESSAGE_PAGE, 1200)]).narrow("", SUBJECT, bytes))
}

#[test]
fn a_narrow_subject_under_the_utf16_page_is_read_as_its_bytes_say() -> Tested<()> {
    let cases: [(Vec<u8>, &str); 9] = [
        (utf16("При"), "При"),
        (utf16("Harbor"), "Harbor"),
        (utf16("Harbor\0"), "Harbor"),
        (utf16("港。"), "港。"),
        (utf16("H"), "H"),
        (b"Harbor".to_vec(), "Harbor"),
        (b"Harbor\0".to_vec(), "Harbor"),
        (b"Caf\xE9 ab".to_vec(), "Café ab"),
        (b"A\x0B\tB".to_vec(), "A\u{b}\tB"),
    ];
    for (bytes, text) in cases {
        let expected = vec![letter("", vec![field("subject", text)], vec![piece(Kind::Heading(1), text)])];
        assert_eq!(subject(&bytes)?, Ok(expected));
    }
    Ok(())
}

#[test]
fn a_utf16_web_body_is_read_in_pairs_under_no_page_and_by_its_mark_under_the_utf16_page() -> Tested<()> {
    let bare_pairs = bare(&[]).binary("", BODY_HTML, &utf16("<p>Tide</p>"));
    assert_eq!(answer(bare_pairs)?, Ok(body_only("Tide")));
    let turned: Vec<u8> = "\u{feff}<p>Tide</p>".encode_utf16().flat_map(u16::to_be_bytes).collect();
    let marked = bare(&[number(WEB_PAGE, 1200)]).binary("", BODY_HTML, &turned);
    assert_eq!(answer(marked)?, Ok(body_only("Tide")));
    Ok(())
}

#[test]
fn an_unreadable_web_body_beside_no_readable_words_refuses_the_message_with_its_page_named() -> Tested<()> {
    let refused = Err("is written in the code page 932, which is not read".to_owned());
    let wordless = stored(b"{\\rtf1 }")?;
    for rich in [&b""[..], b"short", &wordless] {
        assert_eq!(answer(japanese().binary("", BODY_RICH, rich))?, refused);
    }
    Ok(())
}
