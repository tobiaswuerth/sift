use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, noted_page, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::mail_parts::item;
use crate::msg_build::{
    ADDRESS_SMTP, ATTACHED_DATA, ATTACHED_LONG, BODY_HTML, BODY_TEXT, EMBEDDED_HEADER, Fixed, Msg, PART_HEADER,
    RECIPIENT_KIND, SENDER_NAME, SENDER_SMTP, SENT, SHOWN_NAME, SUBJECT, SUBMITTED, TO, attachment_at, embedded_at,
    number, recipient_at, time,
};
use crate::office::Tested;
use crate::zipped::raw;

const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;
const TIME_KIND: u16 = 0x0040;
const UNREAD: u64 = 1361;
const UNREAD_PAGE: u32 = 1361;
const HIGH: &[u8] = b"\xD0\x65";

fn paged(page: u64) -> Msg {
    bare(&[number(MESSAGE_PAGE, page)])
}

fn web_paged(page: u64, body: &[u8]) -> Msg {
    bare(&[number(WEB_PAGE, page)]).binary("", BODY_HTML, body)
}

fn subject_only(subject: &str) -> Vec<Readout> {
    vec![letter("", vec![field("subject", subject)], vec![piece(Kind::Heading(1), subject)])]
}

fn body_only(text: &str) -> Vec<Readout> {
    vec![letter("", Vec::new(), vec![paragraph(text)])]
}

#[test]
fn every_narrow_string_is_read_by_the_code_page_of_the_message() -> Tested<()> {
    let who = recipient_at("", 0);
    let file = attachment_at("", 0);
    let bytes = paged(1250)
        .narrow("", SUBJECT, b"\x9Aip plan")
        .narrow("", SENDER_NAME, b"Milo\x9A Reed")
        .narrow("", SENDER_SMTP, b"milos@example.org")
        .narrow("", BODY_TEXT, b"\x9Aum words.")
        .fixed(&who, PART_HEADER, &[number(RECIPIENT_KIND, TO)])
        .narrow(&who, SHOWN_NAME, b"Ana\x9A Hart")
        .narrow(&who, ADDRESS_SMTP, b"ana@example.org")
        .narrow(&file, ATTACHED_LONG, b"\x9Aeet.txt")
        .binary(&file, ATTACHED_DATA, b"One\n")
        .build()?;
    let fields = vec![field("subject", "šip plan"), field("from", "milos@example.org"), field("to", "ana@example.org")];
    let head = "From: Miloš Reed <milos@example.org>\nTo: Anaš Hart <ana@example.org>";
    let pieces = vec![piece(Kind::Heading(1), "šip plan"), paragraph(head), paragraph("šum words."), item("šeet.txt")];
    assert_eq!(read_outlook(bytes)?, vec![letter("", fields, pieces), raw("šeet.txt", b"One\n")]);
    Ok(())
}

#[test]
fn a_cyrillic_page_utf8_and_a_western_page_each_read_their_narrow_subject() -> Tested<()> {
    let cases: [(u64, &[u8]); 3] = [(1251, b"\xCF\xF0\xE8"), (65001, "Při".as_bytes()), (1252, "é".as_bytes())];
    let mut readouts = Vec::new();
    for (page, bytes) in cases {
        readouts.push(read_outlook(paged(page).narrow("", SUBJECT, bytes).build()?)?);
    }
    assert_eq!(readouts, [subject_only("При"), subject_only("Při"), subject_only("Ã©")]);
    Ok(())
}

#[test]
fn a_narrow_subject_in_the_utf16_page_is_read_in_pairs_of_bytes() -> Tested<()> {
    let bytes = paged(1200).narrow("", SUBJECT, b"P\x00\x59\x01i\x00").build()?;
    assert_eq!(read_outlook(bytes)?, subject_only("Při"));
    Ok(())
}

#[test]
fn only_the_lower_half_of_the_value_names_the_code_page() -> Tested<()> {
    let bytes = paged(0x0000_0001_0000_04E2).narrow("", SUBJECT, b"\x9Aip").build()?;
    assert_eq!(read_outlook(bytes)?, subject_only("šip"));
    Ok(())
}

#[test]
fn a_code_page_property_of_another_type_is_not_taken() -> Tested<()> {
    let wrong = Fixed { id: MESSAGE_PAGE, kind: TIME_KIND, value: 1251 };
    let bytes = bare(&[wrong]).narrow("", SUBJECT, b"Caf\xE9").build()?;
    assert_eq!(read_outlook(bytes)?, subject_only("Café"));
    Ok(())
}

#[test]
fn a_code_page_that_is_not_read_is_noted_only_where_a_byte_is_high() -> Tested<()> {
    let high = paged(UNREAD).narrow("", SUBJECT, HIGH).build()?;
    assert_eq!(read_outlook(high)?, vec![letter("", Vec::new(), vec![noted_page("subject", UNREAD_PAGE)])]);
    let low = paged(UNREAD).narrow("", SUBJECT, b"Harbor plan").build()?;
    assert_eq!(read_outlook(low)?, subject_only("Harbor plan"));
    Ok(())
}

#[test]
fn every_kind_of_narrow_property_in_a_page_that_is_not_read_is_noted_once_beside_what_is_read() -> Tested<()> {
    let who = recipient_at("", 0);
    let other = recipient_at("", 1);
    let file = attachment_at("", 0);
    let bytes = paged(UNREAD)
        .narrow("", SUBJECT, HIGH)
        .narrow("", SENDER_NAME, HIGH)
        .narrow("", SENDER_SMTP, b"mara@example.org")
        .narrow("", BODY_TEXT, HIGH)
        .narrow(&who, SHOWN_NAME, HIGH)
        .narrow(&who, ADDRESS_SMTP, b"\xD0\x65@example.org")
        .narrow(&other, SHOWN_NAME, HIGH)
        .narrow(&other, ADDRESS_SMTP, b"tomas@example.com")
        .narrow(&file, ATTACHED_LONG, b"\xD0\x65.txt")
        .binary(&file, ATTACHED_DATA, b"One\n")
        .build()?;
    let fields = vec![field("from", "mara@example.org"), field("to", "tomas@example.com")];
    let pieces = vec![
        paragraph("From: mara@example.org\nTo: tomas@example.com"),
        noted_page("subject", UNREAD_PAGE),
        noted_page("name of a sender or recipient", UNREAD_PAGE),
        noted_page("address of a sender or recipient", UNREAD_PAGE),
        noted_page("name of an attachment", UNREAD_PAGE),
        noted_page("text", UNREAD_PAGE),
        item("part-1.txt"),
    ];
    assert_eq!(read_outlook(bytes)?, vec![letter("", fields, pieces), raw("part-1.txt", b"One\n")]);
    Ok(())
}

#[test]
fn an_attachment_whose_long_name_is_not_read_takes_the_first_of_its_names_that_is() -> Tested<()> {
    let file = attachment_at("", 0);
    let bytes = paged(UNREAD)
        .narrow(&file, ATTACHED_LONG, b"\xD0\x65.txt")
        .wide(&file, SHOWN_NAME, "tides.txt")
        .binary(&file, ATTACHED_DATA, b"One\n")
        .build()?;
    assert_eq!(read_outlook(bytes)?, vec![letter("", Vec::new(), vec![item("tides.txt")]), raw("tides.txt", b"One\n")]);
    Ok(())
}

#[test]
fn an_embedded_message_is_read_by_its_own_code_page() -> Tested<()> {
    let first = embedded_at("", 0);
    let second = embedded_at("", 1);
    let third = embedded_at("", 2);
    let bytes = paged(1250)
        .narrow("", SUBJECT, b"\x9Aip")
        .wide(&attachment_at("", 0), ATTACHED_LONG, "a")
        .wide(&attachment_at("", 1), ATTACHED_LONG, "b")
        .wide(&attachment_at("", 2), ATTACHED_LONG, "c")
        .fixed(&first, EMBEDDED_HEADER, &[number(MESSAGE_PAGE, 1251)])
        .narrow(&first, SUBJECT, b"\xCF\xF0\xE8")
        .fixed(&second, EMBEDDED_HEADER, &[])
        .narrow(&second, SUBJECT, b"Caf\xE9")
        .fixed(&third, EMBEDDED_HEADER, &[number(MESSAGE_PAGE, UNREAD)])
        .narrow(&third, SUBJECT, HIGH)
        .build()?;
    let pieces = vec![piece(Kind::Heading(1), "šip"), item("a.msg"), item("b.msg"), item("c.msg")];
    let inner = |name: &str, subject: &str| {
        letter(name, vec![field("subject", subject)], vec![piece(Kind::Heading(1), subject)])
    };
    let expected = vec![
        letter("", vec![field("subject", "šip")], pieces),
        inner("a.msg", "При"),
        inner("b.msg", "Café"),
        letter("c.msg", Vec::new(), vec![noted_page("subject", UNREAD_PAGE)]),
    ];
    assert_eq!(read_outlook(bytes)?, expected);
    Ok(())
}

#[test]
fn an_html_body_is_read_by_the_code_page_of_the_web_page() -> Tested<()> {
    let cases: [(u64, &[u8]); 4] = [
        (1252, b"<p>Caf\xC3\xA9</p>"),
        (1251, b"<meta charset=\"utf-8\"><p>\xCF\xF0\xE8</p>"),
        (65001, "<p>Café</p>".as_bytes()),
        (932, b"<p>Harbor plan</p>"),
    ];
    let mut readouts = Vec::new();
    for (page, body) in cases {
        readouts.push(read_outlook(web_paged(page, body).build()?)?);
    }
    assert_eq!(readouts, [body_only("CafÃ©"), body_only("При"), body_only("Café"), body_only("Harbor plan")]);
    Ok(())
}

#[test]
fn an_html_body_in_a_code_page_that_is_not_read_is_noted() -> Tested<()> {
    let read = read_outlook(web_paged(UNREAD, b"<p>\xD0\x65</p>").build()?)?;
    assert_eq!(read, vec![letter("", Vec::new(), vec![noted_page("text", UNREAD_PAGE)])]);
    Ok(())
}

#[test]
fn each_code_page_property_governs_its_own_part_only() -> Tested<()> {
    let html = bare(&[number(MESSAGE_PAGE, 1251)]).binary("", BODY_HTML, "<p>Café</p>".as_bytes()).build()?;
    let narrow = bare(&[number(WEB_PAGE, 1251)]).narrow("", SUBJECT, b"Caf\xE9").build()?;
    assert_eq!(read_outlook(html)?, body_only("Café"));
    assert_eq!(read_outlook(narrow)?, subject_only("Café"));
    Ok(())
}

#[test]
fn a_message_with_a_time_and_both_code_pages_reads_each() -> Tested<()> {
    let entries = [time(SUBMITTED, SENT), number(MESSAGE_PAGE, 1250), number(WEB_PAGE, 1251)];
    let bytes = bare(&entries).narrow("", SUBJECT, b"\x9Aip").binary("", BODY_HTML, b"<p>\xCF\xF0\xE8</p>").build()?;
    let fields = vec![field("subject", "šip"), field("date", "2026-03-10T09:30:00")];
    let pieces = vec![piece(Kind::Heading(1), "šip"), paragraph("Date: 2026-03-10T09:30:00 (UTC)"), paragraph("При")];
    assert_eq!(read_outlook(bytes)?, vec![letter("", fields, pieces)]);
    Ok(())
}
