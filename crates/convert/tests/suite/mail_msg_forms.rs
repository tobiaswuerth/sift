use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, noted_page, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, BODY_RICH, BODY_TEXT, Msg, SUBJECT, number, stored};
use crate::office::Tested;

const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;
const KOREAN: &[u8] = b"<p>\xD0\x65</p>";

fn answer(msg: Msg) -> Tested<Result<Vec<Readout>, String>> {
    Ok(read_outlook(msg.build()?).map_err(|refusal| refusal.to_string()))
}

fn body_only(text: &str) -> Vec<Readout> {
    vec![letter("", Vec::new(), vec![paragraph(text)])]
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn johab() -> Msg {
    bare(&[number(WEB_PAGE, 1361)]).binary("", BODY_HTML, KOREAN)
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
        let shown = text.replace(['\u{b}', '\t'], " ");
        let expected = vec![letter("", vec![field("subject", &shown)], vec![piece(Kind::Heading(1), text)])];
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
fn an_unreadable_web_body_beside_no_readable_words_is_noted_with_its_page_named() -> Tested<()> {
    let noted = Ok(vec![letter("", Vec::new(), vec![noted_page("text", 1361)])]);
    let wordless = stored(b"{\\rtf1 }")?;
    for rich in [&b""[..], b"short", &wordless] {
        assert_eq!(answer(johab().binary("", BODY_RICH, rich))?, noted);
    }
    Ok(())
}

#[test]
fn a_text_that_cannot_be_read_leaves_the_web_body_and_then_the_rich_body_to_be_read() -> Tested<()> {
    let message = || bare(&[number(MESSAGE_PAGE, 1361)]).narrow("", BODY_TEXT, b"\xD0\x65");
    let web = answer(message().wide("", BODY_HTML, "<p>Tide</p>").binary("", BODY_RICH, b"short"))?;
    let rich = answer(message().binary("", BODY_RICH, &stored(b"{\\rtf1 Tide}")?))?;
    assert_eq!([web, rich], [Ok(body_only("Tide")), Ok(body_only("Tide"))]);
    Ok(())
}

#[test]
fn a_rich_body_in_an_unread_page_is_noted() -> Tested<()> {
    let rich = stored(b"{\\rtf1\\ansicpg1361 \\'d0\\'65}")?;
    let noted = Ok(vec![letter("", Vec::new(), vec![noted_page("text", 1361)])]);
    assert_eq!(answer(bare(&[]).binary("", BODY_RICH, &rich))?, noted);
    Ok(())
}

#[test]
fn single_bytes_under_the_turned_utf16_page_are_read_as_such_and_pairs_in_its_order() -> Tested<()> {
    let turned = |text: &str| text.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    let page = b"<p>Hi</p>".to_vec();
    for body in [page, turned("<p>Hi</p>"), turned("\u{feff}<p>Hi</p>")] {
        let own = bare(&[number(WEB_PAGE, 1201)]).binary("", BODY_HTML, &body);
        assert_eq!(answer(own)?, Ok(body_only("Hi")));
        let outer = bare(&[number(MESSAGE_PAGE, 1201)]).binary("", BODY_HTML, &body);
        assert_eq!(answer(outer)?, Ok(body_only("Hi")));
    }
    for bytes in [b"Harbor plan".to_vec(), turned("Harbor plan")] {
        let subject = bare(&[number(MESSAGE_PAGE, 1201)]).narrow("", SUBJECT, &bytes);
        let expected =
            vec![letter("", vec![field("subject", "Harbor plan")], vec![piece(Kind::Heading(1), "Harbor plan")])];
        assert_eq!(answer(subject)?, Ok(expected));
    }
    Ok(())
}
