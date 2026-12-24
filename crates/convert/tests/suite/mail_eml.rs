use sift_core::fields::FieldValue;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};

use crate::mail_build::{
    HEADER_PARAGRAPH, STANDARD_HEAD, base64, eml, field, headed, letter, paragraph, piece, read_mail, standard,
};
use crate::office::{Tested, convert};

const WORDS: &str = "Ferries leave at dawn.\r\n";

fn only(readouts: Vec<Readout>) -> Tested<Readout> {
    let mut all = readouts.into_iter();
    let first = all.next().ok_or("a readout")?;
    assert_eq!(all.len(), 0);
    Ok(first)
}

fn blocks_of(readout: Readout) -> Tested<Vec<Piece>> {
    match readout.body {
        Body::Blocks(pieces) => Ok(pieces),
        other @ (Body::Raw(_) | Body::Refused(_) | Body::Unread(_)) => {
            Err(format!("blocks expected: {other:?}").into())
        }
    }
}

fn read_headed(extra: &[(&str, &str)], body: &str) -> Tested<Readout> {
    only(read_mail(eml(&headed(extra), body))?)
}

fn values(fields: &[FieldValue], name: &str) -> Vec<String> {
    fields.iter().filter(|found| found.name == name).map(|found| found.value.clone()).collect()
}

#[test]
fn the_kinds_of_mail_are_mail_and_outlook_and_both_nest() {
    let kind = |name: &str| sift_convert::kind(name).map(|kind| (kind.name, kind.nests));
    let mail = Some(("mail".to_owned(), true));
    let outlook = Some(("outlook".to_owned(), true));
    assert_eq!(["a.eml", "A.EML", "b.Eml"].map(kind), [mail.clone(), mail.clone(), mail]);
    assert_eq!(["a.msg", "A.MSG", "b.Msg"].map(kind), [outlook.clone(), outlook.clone(), outlook]);
}

#[test]
fn a_plain_message_gives_its_fields_and_its_blocks() -> Tested<()> {
    let readout = read_headed(&[], WORDS)?;
    assert_eq!(readout, standard("", vec![paragraph("Ferries leave at dawn.")]));
    Ok(())
}

#[test]
fn the_fields_come_in_the_order_subject_date_from_to_cc_bcc() -> Tested<()> {
    let readout = read_headed(&[("Bcc", "Dee Fox <dee@example.net>"), ("Cc", "Cy Dunn <cy@example.net>")], WORDS)?;
    let names: Vec<&str> = readout.fields.iter().map(|found| found.name.as_str()).collect();
    assert_eq!(names, ["subject", "date", "from", "to", "cc", "bcc"]);
    Ok(())
}

#[test]
fn an_encoded_word_subject_in_utf8_base64_is_decoded() -> Tested<()> {
    let subject = format!("=?UTF-8?B?{}?=", base64("Caf\u{e9} plan \u{2713}".as_bytes()));
    let readout = read_headed(&[("Subject", &subject)], WORDS)?;
    assert_eq!(values(&readout.fields, "subject"), ["Caf\u{e9} plan \u{2713}"]);
    assert_eq!(blocks_of(readout)?.first(), Some(&piece(Kind::Heading(1), "Caf\u{e9} plan \u{2713}")));
    Ok(())
}

#[test]
fn an_encoded_word_subject_in_latin_one_quoted_printable_is_decoded() -> Tested<()> {
    let readout = read_headed(&[("Subject", "=?ISO-8859-1?Q?Caf=E9_plan?=")], WORDS)?;
    assert_eq!(values(&readout.fields, "subject"), ["Caf\u{e9} plan"]);
    Ok(())
}

#[test]
fn a_latin_one_quoted_printable_body_is_decoded() -> Tested<()> {
    let kind = [("Content-Type", "text/plain; charset=ISO-8859-1"), ("Content-Transfer-Encoding", "quoted-printable")];
    let readout = read_headed(&kind, "Caf=E9 au lait\r\n")?;
    assert_eq!(readout, standard("", vec![paragraph("Caf\u{e9} au lait")]));
    Ok(())
}

#[test]
fn a_base64_utf8_body_is_decoded() -> Tested<()> {
    let kind = [("Content-Type", "text/plain; charset=UTF-8"), ("Content-Transfer-Encoding", "base64")];
    let body = base64("\u{dc}n\u{ef}code \u{2713} text".as_bytes());
    let readout = read_headed(&kind, &body)?;
    assert_eq!(readout, standard("", vec![paragraph("\u{dc}n\u{ef}code \u{2713} text")]));
    Ok(())
}

#[test]
fn a_body_that_claims_utf8_but_holds_latin_one_bytes_keeps_its_letters() -> Tested<()> {
    let head = eml(&headed(&[("Content-Type", "text/plain; charset=UTF-8")]), "");
    let readouts = read_mail([head, b"Caf\xE9 au lait\r\n".to_vec()].concat())?;
    assert_eq!(only(readouts)?, standard("", vec![paragraph("Café au lait")]));
    Ok(())
}

#[test]
fn a_body_that_claims_ascii_but_holds_utf8_bytes_is_read_byte_by_byte_as_latin_one() -> Tested<()> {
    let head = eml(&headed(&[("Content-Type", "text/plain; charset=us-ascii")]), "");
    let readouts = read_mail([head, "Caf\u{e9}\r\n".as_bytes().to_vec()].concat())?;
    assert_eq!(only(readouts)?, standard("", vec![paragraph("Caf\u{c3}\u{a9}")]));
    Ok(())
}

#[test]
fn an_html_only_message_is_read_through_the_html_reader_without_scripts_and_styles() -> Tested<()> {
    let page = "<html><head><style>p { color: red }</style></head><body><script>alert(1)</script>\
                <h2>Notice</h2><p>Lanterns burn.</p></body></html>";
    let readout = read_headed(&[("Content-Type", "text/html; charset=UTF-8")], page)?;
    let alone = convert("page.html", page.as_bytes().to_vec())?;
    let expected = vec![piece(Kind::Heading(2), "Notice"), paragraph("Lanterns burn.")];
    assert_eq!(alone, expected);
    assert_eq!(readout, standard("", expected));
    Ok(())
}

#[test]
fn a_message_with_both_alternatives_uses_the_plain_one() -> Tested<()> {
    let body = "--alt\r\nContent-Type: text/plain\r\n\r\nPlain words.\r\n--alt\r\nContent-Type: text/html\r\n\r\n\
                <p>Html words.</p>\r\n--alt--\r\n";
    let readout = read_headed(&[("Content-Type", "multipart/alternative; boundary=\"alt\"")], body)?;
    assert_eq!(readout, standard("", vec![paragraph("Plain words.")]));
    Ok(())
}

#[test]
fn an_inline_picture_is_listed_beside_the_text_and_named_by_its_kind() -> Tested<()> {
    let picture = base64(b"\x89PNG\r\n");
    let body = format!(
        "--m\r\nContent-Type: image/png\r\nContent-Disposition: inline\r\nContent-Transfer-Encoding: base64\r\n\r\n\
         {picture}\r\n--m\r\nContent-Type: text/plain\r\n\r\nWords.\r\n--m--\r\n"
    );
    let read = read_mail(eml(&headed(&[("Content-Type", "multipart/mixed; boundary=\"m\"")]), &body))?;
    let names: Vec<&str> = read.iter().map(|readout| readout.name.as_str()).collect();
    assert_eq!(names, ["", "part-1.png"]);
    assert_eq!(read.first(), Some(&standard("", vec![paragraph("Words."), piece(Kind::Item, "part-1.png")])));
    Ok(())
}

#[test]
fn a_message_without_a_subject_has_no_subject_field_and_no_heading() -> Tested<()> {
    let head: Vec<(&str, &str)> = STANDARD_HEAD.iter().copied().filter(|(name, _)| *name != "Subject").collect();
    let readout = only(read_mail(eml(&head, WORDS))?)?;
    let expected = letter(
        "",
        vec![field("date", "2026-03-10T09:30:00"), field("from", "mara@example.org"), field("to", "tomas@example.com")],
        vec![paragraph(HEADER_PARAGRAPH), paragraph("Ferries leave at dawn.")],
    );
    assert_eq!(readout, expected);
    Ok(())
}

#[test]
fn several_recipients_a_cc_and_a_group_become_fields_in_header_order() -> Tested<()> {
    let to = "Ana Hart <ana@example.org>, Ben Cole <ben@example.com>, Harbor crew: cy@example.net, dee@example.net;";
    let readout = read_headed(&[("To", to), ("Cc", "Eve Moss <eve@example.org>")], WORDS)?;
    assert_eq!(
        values(&readout.fields, "to"),
        ["ana@example.org", "ben@example.com", "cy@example.net", "dee@example.net"]
    );
    assert_eq!(values(&readout.fields, "cc"), ["eve@example.org"]);
    let pieces = blocks_of(readout)?;
    let line = "From: Mara Quill <mara@example.org>\n\
                To: Ana Hart <ana@example.org>, Ben Cole <ben@example.com>, cy@example.net, dee@example.net\n\
                Cc: Eve Moss <eve@example.org>\nDate: 2026-03-10T09:30:00 (UTC)";
    assert_eq!(pieces.get(1), Some(&paragraph(line)));
    Ok(())
}

#[test]
fn a_recipient_without_an_address_gives_the_name_in_the_field_and_the_line() -> Tested<()> {
    let readout = read_headed(&[("To", "\"Dock Office\"")], WORDS)?;
    assert_eq!(values(&readout.fields, "to"), ["Dock Office"]);
    let pieces = blocks_of(readout)?;
    let line = "From: Mara Quill <mara@example.org>\nTo: Dock Office\nDate: 2026-03-10T09:30:00 (UTC)";
    assert_eq!(pieces.get(1), Some(&paragraph(line)));
    Ok(())
}

#[test]
fn forty_recipients_give_thirty_two_fields_and_forty_names_in_the_line() -> Tested<()> {
    let names: Vec<String> = (0..40).map(|number| format!("user{number}@example.org")).collect();
    let readout = read_headed(&[("To", &names.join(", "))], WORDS)?;
    let first: Vec<String> = names.iter().take(32).cloned().collect();
    assert_eq!(values(&readout.fields, "to"), first);
    assert_eq!(readout.fields.len(), 2 + 1 + 32);
    let pieces = blocks_of(readout)?;
    let line =
        format!("From: Mara Quill <mara@example.org>\nTo: {}\nDate: 2026-03-10T09:30:00 (UTC)", names.join(", "));
    assert_eq!(pieces.get(1), Some(&paragraph(&line)));
    Ok(())
}

#[test]
fn zone_offsets_become_utc_in_the_field_and_in_the_head() -> Tested<()> {
    let cases = [
        ("Tue, 10 Mar 2026 23:30:00 -0500", "2026-03-11T04:30:00"),
        ("Wed, 11 Mar 2026 02:00:00 +0530", "2026-03-10T20:30:00"),
        ("Tue, 10 Mar 2026 09:30:00 GMT", "2026-03-10T09:30:00"),
    ];
    for (header, stamp) in cases {
        let readout = read_headed(&[("Date", header)], WORDS)?;
        assert_eq!(values(&readout.fields, "date"), [stamp], "{header}");
        let pieces = blocks_of(readout)?;
        assert_eq!(
            pieces.get(1).map(|found| found.text.ends_with(&format!("Date: {stamp} (UTC)"))),
            Some(true),
            "{header}"
        );
    }
    Ok(())
}

#[test]
fn a_missing_an_invalid_and_a_pre_1970_date_give_neither_field_nor_line() -> Tested<()> {
    let without: Vec<(&str, &str)> = STANDARD_HEAD.iter().copied().filter(|(name, _)| *name != "Date").collect();
    let missing = only(read_mail(eml(&without, WORDS))?)?;
    let invalid = read_headed(&[("Date", "sometime after lunch")], WORDS)?;
    let impossible = read_headed(&[("Date", "Tue, 32 Mar 2026 09:30:00 +0000")], WORDS)?;
    let early = read_headed(&[("Date", "Wed, 31 Dec 1969 23:00:00 +0000")], WORDS)?;
    let expected = letter(
        "",
        vec![field("subject", "Harbor plan"), field("from", "mara@example.org"), field("to", "tomas@example.com")],
        vec![
            piece(Kind::Heading(1), "Harbor plan"),
            paragraph("From: Mara Quill <mara@example.org>\nTo: Tomas Reed <tomas@example.com>"),
            paragraph("Ferries leave at dawn."),
        ],
    );
    assert_eq!([missing, invalid, impossible, early], [expected.clone(), expected.clone(), expected.clone(), expected]);
    Ok(())
}

#[test]
fn the_start_of_1970_is_a_date() -> Tested<()> {
    let readout = read_headed(&[("Date", "Thu, 01 Jan 1970 00:00:00 +0000")], WORDS)?;
    assert_eq!(values(&readout.fields, "date"), ["1970-01-01T00:00:00"]);
    Ok(())
}
