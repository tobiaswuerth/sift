use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::mail_parts::item;
use crate::msg_build::{
    ATTACHED_LONG, BODY_TEXT, EMBEDDED_HEADER, Fixed, Msg, SUBJECT, attachment_at, embedded_at, number,
};
use crate::office::Tested;

const MESSAGE_LOCALE: u16 = 0x3FF1;
const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;
const TIME_KIND: u16 = 0x0040;

fn located(locale: u64) -> Msg {
    bare(&[number(MESSAGE_LOCALE, locale)])
}

fn subject_of(msg: Msg, bytes: &[u8]) -> Tested<Vec<Readout>> {
    read_outlook(msg.narrow("", SUBJECT, bytes).build()?)
}

fn subject_only(subject: &str) -> Vec<Readout> {
    vec![letter("", vec![field("subject", subject)], vec![piece(Kind::Heading(1), subject)])]
}

fn unread(page: u32) -> String {
    format!("is written in the code page {page}, which is not read")
}

fn refusal(msg: Msg) -> Tested<String> {
    Ok(read_outlook(msg.build()?).err().ok_or("a refusal")?.to_string())
}

#[test]
fn a_message_without_a_code_page_is_read_by_the_page_of_its_locale() -> Tested<()> {
    let cases: [(u64, &[u8], &str); 8] = [
        (1049, b"\xCF\xF0\xE8", "При"),
        (1031, b"\x9Aip \xE9", "šip é"),
        (1029, b"\xF8eka", "řeka"),
        (1032, b"\xE1\xE2", "αβ"),
        (3098, b"\xCF\xF0\xE8", "При"),
        (0xFFFF, b"Caf\xE9", "Café"),
        (1028, b"Harbor plan", "Harbor plan"),
        (2052, b"Harbor plan", "Harbor plan"),
    ];
    for (locale, bytes, subject) in cases {
        assert_eq!(subject_of(located(locale), bytes)?, subject_only(subject), "{locale}");
    }
    Ok(())
}

#[test]
fn a_locale_whose_page_is_not_read_refuses_only_high_bytes() -> Tested<()> {
    for (locale, page) in [(1028_u64, 950_u32), (2052, 936)] {
        let said = refusal(located(locale).narrow("", SUBJECT, b"\x93\xFA"))?;
        assert_eq!(said, unread(page), "{locale}");
    }
    Ok(())
}

#[test]
fn a_locale_governs_the_body_as_it_does_the_subject() -> Tested<()> {
    let bytes = located(1049).narrow("", SUBJECT, b"\xCF").narrow("", BODY_TEXT, b"\xF0\xE8").build()?;
    let pieces = vec![piece(Kind::Heading(1), "П"), paragraph("ри")];
    assert_eq!(read_outlook(bytes)?, vec![letter("", vec![field("subject", "П")], pieces)]);
    Ok(())
}

#[test]
fn the_code_page_of_the_message_wins_over_its_locale() -> Tested<()> {
    let msg = bare(&[number(MESSAGE_PAGE, 1250), number(MESSAGE_LOCALE, 1049)]);
    assert_eq!(subject_of(msg, b"\x9Aip")?, subject_only("šip"));
    Ok(())
}

#[test]
fn a_code_page_of_zero_leaves_the_locale_to_name_the_page() -> Tested<()> {
    let msg = bare(&[number(MESSAGE_PAGE, 0), number(MESSAGE_LOCALE, 1049)]);
    assert_eq!(subject_of(msg, b"\xCF\xF0\xE8")?, subject_only("При"));
    Ok(())
}

#[test]
fn a_locale_of_zero_or_of_another_type_is_not_taken() -> Tested<()> {
    let wrong = Fixed { id: MESSAGE_LOCALE, kind: TIME_KIND, value: 1049 };
    for msg in [located(0), bare(&[wrong])] {
        assert_eq!(subject_of(msg, "Při".as_bytes())?, subject_only("Při"));
    }
    Ok(())
}

#[test]
fn only_the_lower_half_of_the_value_names_the_locale() -> Tested<()> {
    assert_eq!(subject_of(located(0x0000_0001_0000_0419), b"\xCF")?, subject_only("П"));
    Ok(())
}

#[test]
fn the_page_of_the_web_page_does_not_govern_narrow_strings() -> Tested<()> {
    let msg = bare(&[number(MESSAGE_LOCALE, 1049), number(WEB_PAGE, 1250)]);
    assert_eq!(subject_of(msg, b"\xCF")?, subject_only("П"));
    Ok(())
}

#[test]
fn an_embedded_message_is_read_by_its_own_locale() -> Tested<()> {
    let inner = embedded_at("", 0);
    let bytes = located(1029)
        .narrow("", SUBJECT, b"\xF8")
        .wide(&attachment_at("", 0), ATTACHED_LONG, "a")
        .fixed(&inner, EMBEDDED_HEADER, &[number(MESSAGE_LOCALE, 1049)])
        .narrow(&inner, SUBJECT, b"\xF8")
        .build()?;
    let expected = vec![
        letter("", vec![field("subject", "ř")], vec![piece(Kind::Heading(1), "ř"), item("a.msg")]),
        letter("a.msg", vec![field("subject", "ш")], vec![piece(Kind::Heading(1), "ш")]),
    ];
    assert_eq!(read_outlook(bytes)?, expected);
    Ok(())
}
