use std::fs;

use sift_core::text::Kind;
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;

use crate::mail_build::{
    attached, field, headed, letter, mixed, paragraph, piece, read_mail, read_outlook, standard, under,
};
use crate::mail_parts::{item, outer};
use crate::msg_build::{
    Attachment, BODY_TEXT, CC, EMBEDDED_HEADER, Msg, Recipient, SENDER_NAME, SENDER_SMTP, SUBJECT, SUBMITTED, TO,
    TOP_HEADER, chained, embedded_at, named, standard_msg, texts, time,
};
use crate::office::{Tested, read_sent};
use crate::zipped::{TOO_DEEP, archive, listing, raw, read, refused};

const INNER_SENT: u64 = 1_773_079_500;
const NO_MESSAGE: &str = "is not an Outlook message that can be read";

fn inner(at: &str) -> Msg {
    let who = Recipient { name: "Ivo Lane", smtp: "ivo@example.net", kind: Some(TO) };
    let copy = Recipient { name: "Cy Dunn", smtp: "cy@example.net", kind: Some(CC) };
    Msg::new()
        .fixed(at, EMBEDDED_HEADER, &[time(SUBMITTED, INNER_SENT)])
        .wide(at, SUBJECT, "Inner note")
        .wide(at, BODY_TEXT, "Inner words.")
        .wide(at, SENDER_NAME, "Noor Vale")
        .wide(at, SENDER_SMTP, "noor@example.net")
        .recipient(at, 0, &who)
        .recipient(at, 1, &copy)
        .attachment(at, 0, &texts("deep.txt", b"Deep\n"))
}

pub(crate) fn forwarding() -> Tested<Vec<u8>> {
    let embedded = embedded_at("", 0);
    standard_msg("", TOP_HEADER).attachment("", 0, &named("forward")).with(inner(&embedded)).build()
}

fn refusal(bytes: Vec<u8>) -> Tested<String> {
    Ok(read_outlook(bytes).err().ok_or("a refusal")?.to_string())
}

fn names(readouts: &[Readout]) -> Vec<&str> {
    readouts.iter().map(|readout| readout.name.as_str()).collect()
}

#[test]
fn attachments_are_named_by_the_long_name_then_the_short_name_then_the_shown_name() -> Tested<()> {
    let full = Attachment {
        long: Some("Quarterly report.txt"),
        short: Some("QUARTE~1.TXT"),
        shown: Some("Quarterly"),
        data: Some(b"One\n"),
    };
    let short =
        Attachment { short: Some("NOTES~1.TXT"), shown: Some("notes"), data: Some(b"Two\n"), ..Attachment::default() };
    let shown = Attachment { shown: Some("plain.txt"), data: Some(b"Three\n"), ..Attachment::default() };
    let empty = Attachment { long: Some(""), short: Some("tail.txt"), data: Some(b"Four\n"), ..Attachment::default() };
    let folder =
        Attachment { long: Some("reports/"), short: Some("last.txt"), data: Some(b"Five\n"), ..Attachment::default() };
    let bytes = standard_msg("", TOP_HEADER)
        .attachment("", 0, &full)
        .attachment("", 1, &short)
        .attachment("", 2, &shown)
        .attachment("", 3, &empty)
        .attachment("", 4, &folder)
        .build()?;
    let listed = ["Quarterly report.txt", "NOTES~1.TXT", "plain.txt", "tail.txt", "last.txt"];
    let expected = vec![
        outer_msg(&listed),
        raw("Quarterly report.txt", b"One\n"),
        raw("NOTES~1.TXT", b"Two\n"),
        raw("plain.txt", b"Three\n"),
        raw("tail.txt", b"Four\n"),
        raw("last.txt", b"Five\n"),
    ];
    assert_eq!(read_outlook(bytes)?, expected);
    Ok(())
}

#[test]
fn an_attachment_and_an_inner_message_without_a_name_are_called_by_their_place() -> Tested<()> {
    let embedded = embedded_at("", 1);
    let bytes = standard_msg("", TOP_HEADER)
        .attachment("", 0, &Attachment { long: Some("  "), data: Some(b"One\n"), ..Attachment::default() })
        .attachment("", 1, &Attachment::default())
        .with(inner(&embedded))
        .build()?;
    let read = read_outlook(bytes)?;
    assert_eq!(read.first(), Some(&outer_msg(&["part-1", "message-2.msg"])));
    assert_eq!(names(&read), ["", "message-2.msg", "message-2.msg/deep.txt"]);
    Ok(())
}

fn outer_msg(items: &[&str]) -> Readout {
    let rest = [vec![paragraph("Ferries leave at dawn.")], items.iter().map(|name| item(name)).collect()].concat();
    standard("", rest)
}

#[test]
fn a_path_in_an_attachment_name_is_cut_to_its_last_part_and_equal_names_are_told_apart() -> Tested<()> {
    let bytes = standard_msg("", TOP_HEADER)
        .attachment("", 0, &texts("reports\\2026\\notes.txt", b"One\n"))
        .attachment("", 1, &texts("shared/notes.txt", b"Two\n"))
        .build()?;
    let expected =
        vec![outer_msg(&["notes.txt", "notes (2).txt"]), raw("notes.txt", b"One\n"), raw("notes (2).txt", b"Two\n")];
    assert_eq!(read_outlook(bytes)?, expected);
    Ok(())
}

#[test]
fn a_sound_and_an_attachment_without_data_are_listed_and_not_read() -> Tested<()> {
    let bytes = standard_msg("", TOP_HEADER)
        .attachment("", 0, &texts("song.mp3", b"ID3"))
        .attachment("", 1, &named("missing.txt"))
        .build()?;
    assert_eq!(read_outlook(bytes)?, vec![outer_msg(&["song.mp3", "missing.txt"])]);
    Ok(())
}

#[test]
fn an_embedded_message_is_read_with_its_own_fields_recipients_and_attachment() -> Tested<()> {
    let readouts = read_outlook(forwarding()?)?;
    let head = "From: Noor Vale <noor@example.net>\nTo: Ivo Lane <ivo@example.net>\nCc: Cy Dunn <cy@example.net>\n\
                Date: 2026-03-09T18:05:00 (UTC)";
    let fields = vec![
        field("subject", "Inner note"),
        field("date", "2026-03-09T18:05:00"),
        field("from", "noor@example.net"),
        field("to", "ivo@example.net"),
        field("cc", "cy@example.net"),
    ];
    let pieces =
        vec![piece(Kind::Heading(1), "Inner note"), paragraph(head), paragraph("Inner words."), item("deep.txt")];
    let expected = vec![
        outer_msg(&["forward.msg"]),
        letter("forward.msg", fields, pieces),
        raw("forward.msg/deep.txt", b"Deep\n"),
    ];
    assert_eq!(readouts, expected);
    Ok(())
}

#[test]
fn an_embedded_message_keeps_a_name_that_already_ends_in_msg() -> Tested<()> {
    let embedded = embedded_at("", 0);
    let bytes = standard_msg("", TOP_HEADER).attachment("", 0, &named("Forward.MSG")).with(inner(&embedded)).build()?;
    assert_eq!(names(&read_outlook(bytes)?), ["", "Forward.MSG", "Forward.MSG/deep.txt"]);
    Ok(())
}

#[test]
fn messages_inside_each_other_read_three_and_refuse_the_fourth() -> Tested<()> {
    let readouts = read_outlook(chained()?)?;
    assert_eq!(names(&readouts), ["", "a.msg", "a.msg/b.msg", "a.msg/b.msg/c.msg"]);
    assert_eq!(readouts.get(3), Some(&refused("a.msg/b.msg/c.msg", TOO_DEEP)));
    let subjects: Vec<&str> =
        readouts.iter().take(3).filter_map(|found| found.fields.first()).map(|found| found.value.as_str()).collect();
    assert_eq!(subjects, ["Harbor plan", "A", "B"]);
    Ok(())
}

#[test]
fn a_damaged_embedded_message_is_refused_alone() -> Tested<()> {
    let broken = embedded_at("", 0);
    let bytes = standard_msg("", TOP_HEADER)
        .attachment("", 0, &named("broken"))
        .wide(&broken, SUBJECT, "No properties")
        .attachment("", 1, &texts("kept.txt", b"Kept\n"))
        .build()?;
    let expected =
        vec![outer_msg(&["broken.msg", "kept.txt"]), refused("broken.msg", NO_MESSAGE), raw("kept.txt", b"Kept\n")];
    assert_eq!(read_outlook(bytes)?, expected);
    Ok(())
}

#[test]
fn a_message_attached_to_a_mail_is_read_under_its_name() -> Tested<()> {
    let msg = standard_msg("", TOP_HEADER).build()?;
    let part = attached("inner.msg", "application/vnd.ms-outlook", &msg);
    let mail = mixed("outer", &headed(&[]), "Outer words.", &[part]);
    let expected = [vec![outer(&["inner.msg"])], under("inner.msg", read_outlook(msg)?)].concat();
    assert_eq!(read_mail(mail)?, expected);
    Ok(())
}

#[test]
fn a_message_in_a_zip_is_read_under_its_path() -> Tested<()> {
    let msg = forwarding()?;
    let packed = archive(&[("mail/note.msg", &msg)])?;
    let expected = [vec![listing("", &["mail/note.msg"])], under("mail/note.msg", read_outlook(msg)?)].concat();
    assert_eq!(read(packed)?, expected);
    Ok(())
}

#[test]
fn the_same_message_by_path_gives_the_readouts_it_gives_as_bytes() -> Tested<()> {
    let bytes = forwarding()?;
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("note.msg");
    fs::write(&path, &bytes)?;
    let size = u64::try_from(bytes.len())?;
    let by_path = read_sent("note.msg", Sent::Path { path: path.to_string_lossy().into_owned(), size })?;
    assert_eq!(by_path, read_outlook(bytes)?);
    assert_eq!(by_path.len(), 3);
    Ok(())
}

#[test]
fn bytes_that_are_no_compound_file_are_refused() -> Tested<()> {
    let small = refusal(b"not a compound file at all".to_vec())?;
    let large = refusal(vec![b'x'; 2048])?;
    assert_eq!(small, format!("{NO_MESSAGE}: Invalid CFB file (26 bytes is too small)"));
    assert_eq!(large.split(" (").next(), Some(format!("{NO_MESSAGE}: Invalid CFB file").as_str()));
    Ok(())
}

#[test]
fn a_compound_file_without_the_properties_stream_is_refused() -> Tested<()> {
    let reason = refusal(Msg::new().wide("", SUBJECT, "Harbor plan").build()?)?;
    assert_eq!(reason, NO_MESSAGE);
    Ok(())
}

#[test]
fn a_truncated_message_is_refused_or_read_without_what_is_lost() -> Tested<()> {
    let bytes = forwarding()?;
    for length in [0, 100, 512, bytes.len() / 2] {
        let cut = bytes.get(..length).ok_or("a prefix")?.to_vec();
        let reason = refusal(cut)?;
        assert_eq!(reason.split(':').next(), Some(NO_MESSAGE), "{length}");
    }
    Ok(())
}
