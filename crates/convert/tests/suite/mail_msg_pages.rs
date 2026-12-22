use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::mail_parts::item;
use crate::msg_build::{
    ADDRESS_SMTP, ATTACHED_DATA, ATTACHED_LONG, BODY_HTML, BODY_TEXT, EMBEDDED_HEADER, Fixed, Msg, PART_HEADER,
    RECIPIENT_KIND, SENDER_NAME, SENDER_SMTP, SENT, SHOWN_NAME, SUBJECT, SUBMITTED, TO, attachment_at, embedded_at,
    number, recipient_at, time,
};
use crate::office::Tested;
use crate::zipped::{raw, refused};

const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;
const TIME_KIND: u16 = 0x0040;

fn paged(page: u64) -> Msg {
    bare(&[number(MESSAGE_PAGE, page)])
}

fn web_paged(page: u64, body: &[u8]) -> Msg {
    bare(&[number(WEB_PAGE, page)]).binary("", BODY_HTML, body)
}

fn unread(page: u32) -> String {
    format!("is written in the code page {page}, which is not read")
}

fn subject_only(subject: &str) -> Vec<Readout> {
    vec![letter("", vec![field("subject", subject)], vec![piece(Kind::Heading(1), subject)])]
}

fn body_only(text: &str) -> Vec<Readout> {
    vec![letter("", Vec::new(), vec![paragraph(text)])]
}

fn refusal(msg: Msg) -> Tested<String> {
    Ok(read_outlook(msg.build()?).err().ok_or("a refusal")?.to_string())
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
fn a_code_page_that_is_not_read_refuses_the_message_only_where_a_byte_is_high() -> Tested<()> {
    let high = refusal(paged(932).narrow("", SUBJECT, b"\x93\xFA"))?;
    assert_eq!(high, unread(932));
    let low = paged(932).narrow("", SUBJECT, b"Harbor plan").build()?;
    assert_eq!(read_outlook(low)?, subject_only("Harbor plan"));
    Ok(())
}

#[test]
fn every_narrow_property_in_a_page_that_is_not_read_refuses_the_message() -> Tested<()> {
    let who = recipient_at("", 0);
    let file = attachment_at("", 0);
    let high: &[u8] = b"\x93\xFA";
    let cases = [
        paged(932).narrow("", SENDER_NAME, high),
        paged(932).narrow("", SENDER_SMTP, high),
        paged(932).narrow("", BODY_TEXT, high),
        paged(932).narrow("", BODY_HTML, high),
        paged(932).narrow(&who, SHOWN_NAME, high),
        paged(932).narrow(&who, ADDRESS_SMTP, high),
        paged(932).narrow(&file, ATTACHED_LONG, high),
    ];
    let mut reasons = Vec::new();
    for case in cases {
        reasons.push(refusal(case)?);
    }
    assert_eq!(reasons, vec![unread(932); 7]);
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
        .fixed(&third, EMBEDDED_HEADER, &[number(MESSAGE_PAGE, 932)])
        .narrow(&third, SUBJECT, b"\x93\xFA")
        .build()?;
    let pieces = vec![piece(Kind::Heading(1), "šip"), item("a.msg"), item("b.msg"), item("c.msg")];
    let inner = |name: &str, subject: &str| {
        letter(name, vec![field("subject", subject)], vec![piece(Kind::Heading(1), subject)])
    };
    let expected = vec![
        letter("", vec![field("subject", "šip")], pieces),
        inner("a.msg", "При"),
        inner("b.msg", "Café"),
        refused("c.msg", &unread(932)),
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
fn an_html_body_in_a_code_page_that_is_not_read_refuses_the_message() -> Tested<()> {
    assert_eq!(refusal(web_paged(932, b"<p>\x93\xFA</p>"))?, unread(932));
    Ok(())
}

#[test]
fn each_code_page_property_governs_its_own_part_only() -> Tested<()> {
    let html = bare(&[number(MESSAGE_PAGE, 1251)]).binary("", BODY_HTML, "<p>Café</p>".as_bytes()).build()?;
    let narrow = bare(&[number(WEB_PAGE, 1251)]).narrow("", SUBJECT, b"Caf\xE9").build()?;
    assert_eq!(read_outlook(html)?, body_only("CafГ©"));
    assert_eq!(read_outlook(narrow)?, subject_only("Café"));
    Ok(())
}

#[test]
fn a_message_with_a_time_and_both_code_pages_reads_each() -> Tested<()> {
    let entries = [time(SUBMITTED, SENT), number(MESSAGE_PAGE, 1250), number(WEB_PAGE, 1251)];
    let bytes = bare(&entries).narrow("", SUBJECT, b"\x9Aip").binary("", BODY_HTML, b"<p>\xCF\xF0\xE8</p>").build()?;
    let fields = vec![field("subject", "šip"), field("date", "2026-03-10T09:30:00")];
    let pieces = vec![piece(Kind::Heading(1), "šip"), paragraph("Date: 2026-03-10T09:30:00"), paragraph("При")];
    assert_eq!(read_outlook(bytes)?, vec![letter("", fields, pieces)]);
    Ok(())
}
