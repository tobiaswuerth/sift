use std::slice::from_ref;

use sift_proto::readout::{Body, Readout};

use crate::mail_build::{attached, base64, eml, headed, inlined, mixed, paragraph, read_mail, read_outlook, standard};
use crate::mail_parts::item;
use crate::msg_build::{BODY_RICH, BODY_TEXT, Msg, TOP_HEADER, standard_msg, texts};
use crate::office::{Tested, joined};
use crate::picture_kit::{inner_picture, unhexed};
use crate::picture_samples::PNG;
use crate::zipped::raw;

const WORDS: &str = "Ferries leave at dawn.";
const INVITATION: &str = "BEGIN:VCALENDAR\r\nSUMMARY:Harbor walk\r\nEND:VCALENDAR\r\n";
const SIGNED_CLASS: &str = "IPM.Note.SMIME.MultipartSigned";
const MESSAGE_CLASS: u16 = 0x001A;

fn formed(kind: &str, parts: &[String]) -> Vec<u8> {
    let body = joined(parts, |part| format!("--form\r\n{part}\r\n"));
    eml(&headed(&[("Content-Type", &format!("{kind}; boundary=\"form\""))]), &format!("{body}--form--\r\n"))
}

fn part(kind: &str, text: &str) -> String {
    format!("Content-Type: {kind}\r\n\r\n{text}")
}

fn alternatives(parts: &[String]) -> Tested<Vec<Readout>> {
    read_mail(formed("multipart/alternative", parts))
}

fn told(text: &str) -> Vec<Readout> {
    vec![standard("", vec![paragraph(text)])]
}

#[test]
fn a_plain_form_without_words_gives_way_to_the_web_page_beside_it() -> Tested<()> {
    let web = part("text/html", "<p>Invoice due Friday</p>");
    for plain in ["", "\r\n\r\n", " \t "] {
        let read = alternatives(&[part("text/plain", plain), web.clone()])?;
        assert_eq!(read, told("Invoice due Friday"), "{plain:?}");
    }
    let unread = part("text/plain; charset=x-cp50227", "\x1b$)Awords");
    assert_eq!(alternatives(&[unread.clone(), web.clone()])?, told("Invoice due Friday"));
    assert_eq!(alternatives(&[unread.clone(), part("text/html", "<p></p>")])?, alternatives(&[unread])?);
    assert_eq!(alternatives(&[part("text/plain", "View in a browser"), web])?, told("View in a browser"));
    assert_eq!(alternatives(&[part("text/plain", ""), part("text/html", "")])?, vec![standard("", Vec::new())]);
    Ok(())
}

#[test]
fn a_picture_between_the_texts_of_a_mail_is_a_document() -> Tested<()> {
    let small = unhexed(PNG)?;
    let photo = inlined("quay.png", "image/png", &small);
    let more = part("text/plain", "More words.");
    let expected = |name: &str, texts: &[&str]| {
        let words = texts.iter().map(|text| paragraph(text)).chain([item(name)]).collect();
        vec![standard("", words), inner_picture(name, &small)]
    };
    let read = read_mail(mixed("cut", &headed(&[]), WORDS, &[photo.clone(), format!("{more}\r\n")]))?;
    assert_eq!(read, expected("quay.png", &[WORDS, "More words."]));
    let unnamed = photo.replace("; name=\"quay.png\"", "").replace("; filename=\"quay.png\"", "");
    assert_eq!(read_mail(mixed("cut", &headed(&[]), WORDS, &[unnamed]))?, expected("part-1.png", &[WORDS]));
    let plain = photo.replace("Content-Disposition: inline; filename=\"quay.png\"\r\n", "");
    assert_eq!(read_mail(mixed("cut", &headed(&[]), WORDS, &[plain]))?, expected("quay.png", &[WORDS]));
    Ok(())
}

#[test]
fn a_picture_beside_both_forms_of_a_text_is_listed_once_and_in_its_place() -> Tested<()> {
    let small = unhexed(PNG)?;
    let inner = [part("text/plain", WORDS), part("text/html", "<p>Web words</p>")];
    let forms = joined(&inner, |form| format!("--in\r\n{form}\r\n"));
    let forms = format!("Content-Type: multipart/alternative; boundary=in\r\n\r\n{forms}--in--\r\n");
    let parts = [forms, inlined("quay.png", "image/png", &small), attached("plan.txt", "text/plain", b"Plan\n")];
    let words = vec![paragraph(WORDS), item("quay.png"), item("plan.txt")];
    let expected = vec![standard("", words), inner_picture("quay.png", &small), raw("plan.txt", b"Plan\n")];
    assert_eq!(read_mail(formed("multipart/mixed", &parts))?, expected);
    Ok(())
}

#[test]
fn a_mail_that_is_one_picture_holds_that_picture() -> Tested<()> {
    let small = unhexed(PNG)?;
    let kind = [("Content-Type", "image/png; name=quay.png"), ("Content-Transfer-Encoding", "base64")];
    let read = read_mail(eml(&headed(&kind), &base64(&small)))?;
    assert_eq!(read, vec![standard("", vec![item("quay.png")]), inner_picture("quay.png", &small)]);
    Ok(())
}

#[test]
fn a_mail_whose_only_text_is_of_another_kind_shows_that_text() -> Tested<()> {
    let shown = paragraph("BEGIN:VCALENDAR\nSUMMARY:Harbor walk\nEND:VCALENDAR");
    let kind = [("Content-Type", "text/calendar; method=REQUEST; charset=UTF-8")];
    assert_eq!(read_mail(eml(&headed(&kind), INVITATION))?, vec![standard("", vec![shown.clone()])]);
    let calendar = part("text/calendar", INVITATION);
    assert_eq!(alternatives(from_ref(&calendar))?, vec![standard("", vec![shown])]);
    assert_eq!(
        alternatives(&[part("text/plain", WORDS), calendar])?,
        vec![standard("", vec![paragraph(WORDS), item("part-1")])]
    );
    let enriched = [("Content-Type", "text/enriched")];
    assert_eq!(read_mail(eml(&headed(&enriched), WORDS))?, told(WORDS));
    let named = [("Content-Type", "text/calendar"), ("Content-Disposition", "attachment; filename=walk.ics")];
    assert_eq!(read_mail(eml(&headed(&named), INVITATION))?, vec![standard("", vec![item("walk.ics")])]);
    Ok(())
}

fn wordless(class: &str) -> Msg {
    standard_msg("", TOP_HEADER).wide("", MESSAGE_CLASS, class).wide("", BODY_TEXT, "")
}

#[test]
fn a_signed_outlook_message_shows_the_text_and_the_attachments_that_were_signed() -> Tested<()> {
    let inner = joined(&[part("text/plain", WORDS), attached("plan.txt", "text/plain", b"Plan\n")], |part| {
        format!("--in\r\n{part}\r\n")
    });
    let inner = format!("Content-Type: multipart/mixed; boundary=in\r\n\r\n{inner}--in--\r\n");
    let seal = attached("smime.p7s", "application/pkcs7-signature", b"seal");
    let signed = joined(&[inner, seal], |part| format!("--out\r\n{part}\r\n"));
    let signed = format!("Content-Type: multipart/signed; boundary=out\r\n\r\n{signed}--out--\r\n").into_bytes();
    let read = read_outlook(wordless(SIGNED_CLASS).attachment("", 0, &texts("smime.p7m", &signed)).build()?)?;
    let words = vec![paragraph(WORDS), item("plan.txt"), item("smime.p7s")];
    assert_eq!(read, vec![standard("", words.clone()), raw("plan.txt", b"Plan\n")]);
    let damaged = wordless(SIGNED_CLASS).binary("", BODY_RICH, b"short");
    let unread = "The text of this message cannot be read (holds a rich text body that cannot be unpacked): open the \
                  message in a mail program to read it";
    let opened = read_outlook(damaged.attachment("", 0, &texts("smime.p7m", &signed)).build()?)?;
    let words = [vec![paragraph(unread)], words].concat();
    assert_eq!(opened, vec![standard("", words), raw("plan.txt", b"Plan\n")]);
    let sealed = wordless("IPM.Note.SMIME").attachment("", 0, &texts("smime.p7m", b"sealed")).build()?;
    assert_eq!(read_outlook(sealed)?, vec![standard("", vec![item("smime.p7m")])]);
    let report = "REPORT.IPM.Note.SMIME.MultipartSigned.NDR";
    let undelivered = wordless(report).attachment("", 0, &texts("smime.p7m", &signed)).build()?;
    assert_eq!(read_outlook(undelivered)?, vec![standard("", vec![item("smime.p7m")])]);
    let bare = wordless(SIGNED_CLASS).build()?;
    assert_eq!(read_outlook(bare)?, vec![standard("", Vec::new())]);
    let broken = wordless(SIGNED_CLASS).attachment("", 0, &texts("smime.p7m", b"")).build()?;
    let enclosing = attached("plan.txt", "text/plain", b"Plan\n");
    let wrapped =
        format!("Content-Type: multipart/mixed; boundary=in\r\n\r\n--in\r\n{enclosing}\r\n--in--\r\n").into_bytes();
    let picked = wordless(SIGNED_CLASS).attachment("", 0, &texts("smime.p7m", &wrapped)).build()?;
    assert_eq!(read_outlook(picked)?, vec![standard("", vec![item("plan.txt")]), raw("plan.txt", b"Plan\n")]);
    let silent = wordless(SIGNED_CLASS).attachment("", 0, &texts("smime.p7m", b"Subject: x\r\n\r\n")).build()?;
    assert_eq!(read_outlook(silent)?, vec![standard("", vec![item("smime.p7m")])]);
    let note = "The signed text cannot be read (is not a message that can be read): open the message in a mail program to \
                read it";
    assert_eq!(read_outlook(broken)?, vec![standard("", vec![paragraph(note), item("smime.p7m")])]);
    Ok(())
}

#[test]
fn a_plain_text_of_a_mail_without_a_blank_line_is_read_however_long() -> Tested<()> {
    let lines = 24_000_usize;
    let long = format!("{}\r\n", "tide ".repeat(10)).repeat(lines);
    let read = read_mail(eml(&headed(&[]), &long))?;
    let Some(Body::Blocks(pieces)) = read.first().map(|one| &one.body) else { return Err("blocks".into()) };
    let told: usize =
        pieces.iter().filter(|piece| piece.text.contains("tide")).map(|piece| piece.text.lines().count()).sum();
    assert_eq!(told, lines);
    Ok(())
}

#[test]
fn a_mail_whose_web_text_cannot_be_read_says_so_and_keeps_its_attachments() -> Tested<()> {
    let wide = format!("<table><tr><td>a<td>b<tr><td>c<td>{}</table>", "x".repeat((1 << 20) + 1));
    let web = format!("Content-Type: text/html\r\n\r\n{wide}\r\n");
    let read =
        read_mail(mixed("outer", &headed(&[]), "", &[web, attached("tides.txt", "text/plain", b"High at six\n")]))?;
    let told = "The text of this message cannot be read (the converter produced blocks beyond the size limit: split the \
                file): open the message in a mail program to read it";
    let Some(Body::Blocks(pieces)) = read.first().map(|one| &one.body) else { return Err("blocks".into()) };
    assert_eq!(pieces.iter().filter(|piece| piece.text == told).count(), 1);
    assert_eq!(read.last(), Some(&raw("tides.txt", b"High at six\n")));
    Ok(())
}

#[test]
fn a_mail_to_very_many_is_read_with_every_one_of_them() -> Tested<()> {
    let crowd = |name: &str| {
        let listed = joined(0..10_000, |number| format!("Mara Quay <{name}.{number:05}@harbor.example.org>,\r\n "));
        listed.trim_end_matches([',', '\r', '\n', ' ']).to_owned()
    };
    let read = read_mail(eml(&headed(&[("To", &crowd("to")), ("Cc", &crowd("cc"))]), WORDS))?;
    let Some(Body::Blocks(pieces)) = read.first().map(|one| &one.body) else { return Err("blocks".into()) };
    let told = |name: &str| -> usize { pieces.iter().map(|piece| piece.text.matches(name).count()).sum() };
    assert_eq!((told("<to."), told("<cc.")), (10_000, 10_000));
    assert!(pieces.iter().all(|piece| piece.text.len() <= 512 << 10), "a block of the head is too long");
    assert_eq!(pieces.last().map(|piece| piece.text.as_str()), Some(WORDS));
    Ok(())
}

#[test]
fn a_signed_outlook_message_that_says_its_text_itself_is_not_opened() -> Tested<()> {
    let sealed = texts("smime.p7m", b"Content-Type: text/plain\r\n\r\nSealed words.\r\n");
    let spoken = wordless(SIGNED_CLASS).wide("", BODY_TEXT, WORDS).attachment("", 0, &sealed).build()?;
    assert_eq!(read_outlook(spoken)?, vec![standard("", vec![paragraph(WORDS), item("smime.p7m")])]);
    Ok(())
}
