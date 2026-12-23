use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{eml, field, letter, paragraph, piece, read_mail, read_outlook};
use crate::mail_items::{CLASS, END, JANUARY, PLACE, START, START_ZONE, appointment, known, zone, zurich};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_TEXT, Fixed, SUBJECT, time};
use crate::office::Tested;

const FIELD_ROOM: usize = 1 << 10;
const TICKS: u64 = 10_000_000;
const NEW_YEAR_OF_1958: u64 = 130_391 * 86_400;
const BIRTHDAY: u64 = 130_401 * 86_400 + 82_800;
const NAMED_ENTRIES: &str = "__substg1.0_00030102";
const NAME_AREA: usize = 64;
const SIZE_AT: usize = 120;
const LOST: &str =
    "The times, place, name or address of this item cannot be read (is not an Outlook message that can be read: ";

const fn at_1601(id: u16, seconds: u64) -> Fixed {
    Fixed { value: seconds.saturating_mul(TICKS), ..time(id, 0) }
}

fn overstated(mut bytes: Vec<u8>, stream: &str) -> Tested<Vec<u8>> {
    let mut name: Vec<u8> = stream.encode_utf16().flat_map(u16::to_le_bytes).collect();
    name.resize(NAME_AREA, 0);
    let entry = bytes.windows(NAME_AREA).position(|window| window == name).ok_or("the stream")?;
    let size = entry.saturating_add(SIZE_AT);
    let stated = bytes.get_mut(size..size.saturating_add(2)).ok_or("its size")?;
    stated.copy_from_slice(&4_000_u16.to_le_bytes());
    Ok(bytes)
}

fn own(bytes: Vec<u8>) -> Tested<Readout> {
    Ok(read_outlook(bytes)?.into_iter().next().ok_or("a message")?)
}

#[test]
fn a_place_too_long_for_a_field_keeps_its_line_and_the_message_is_read() -> Tested<()> {
    for (length, kept) in [(FIELD_ROOM, true), (FIELD_ROOM + 1, false)] {
        let place = "a".repeat(length);
        let msg = bare(&[]).with(known()).wide("", CLASS, "IPM.Appointment").wide("", PLACE, &place);
        let fields = kept.then(|| field("place", &place)).into_iter().collect();
        assert_eq!(own(msg.build()?)?, letter("", fields, vec![paragraph(&format!("Place: {place}"))]), "{length}");
    }
    Ok(())
}

#[test]
fn a_subject_too_long_for_a_field_stays_the_heading() -> Tested<()> {
    let subject = "é".repeat(FIELD_ROOM / 2 + 1);
    let expected = vec![letter("", Vec::new(), vec![piece(Kind::Heading(1), &subject)])];
    assert_eq!(read_outlook(bare(&[]).wide("", SUBJECT, &subject).build()?)?, expected);
    assert_eq!(read_mail(eml(&[("Subject", &subject)], ""))?, expected);
    Ok(())
}

#[test]
fn a_field_holds_no_control_characters() -> Tested<()> {
    let msg = bare(&[]).wide("", SUBJECT, "Har\u{1b}[31mbor\tplan\u{85}of\r\n\u{7}\u{9b}May");
    let expected = vec![field("subject", "Har[31mbor plan of  May")];
    assert_eq!(own(msg.build()?)?.fields, expected);
    let mail = read_mail(eml(&[("Subject", "=?utf-8?Q?Har=1Bbor=09plan=07?=")], ""))?;
    assert_eq!(mail.first().map(|own| own.fields.clone()), Some(vec![field("subject", "Harbor plan")]));
    Ok(())
}

#[test]
fn a_damaged_list_of_names_leaves_ordinary_mail_as_it_is() -> Tested<()> {
    let note = |class: &str| {
        let msg = bare(&[]).with(known()).wide("", SUBJECT, "Tides").wide("", BODY_TEXT, "Dawn.");
        overstated(if class.is_empty() { msg } else { msg.wide("", CLASS, class) }.build()?, NAMED_ENTRIES)
    };
    let expected =
        letter("", vec![field("subject", "Tides")], vec![piece(Kind::Heading(1), "Tides"), paragraph("Dawn.")]);
    for class in ["", "IPM.Note"] {
        assert_eq!(own(note(class)?)?, expected, "{class}");
    }
    Ok(())
}

#[test]
fn a_damaged_list_of_names_of_an_appointment_is_told_in_a_note() -> Tested<()> {
    let msg = appointment(JANUARY, JANUARY).wide("", SUBJECT, "Tour").wide("", BODY_TEXT, "Dawn.");
    let read = own(overstated(msg.build()?, NAMED_ENTRIES)?)?;
    let Readout { fields, body, .. } = read;
    assert_eq!(fields, [field("subject", "Tour")]);
    let sift_proto::readout::Body::Blocks(pieces) = body else { return Err("blocks".into()) };
    let said: Vec<&str> = pieces.iter().map(|piece| piece.text.as_str()).collect();
    assert_eq!((said.len(), said.first(), said.last()), (3, Some(&"Tour"), Some(&"Dawn.")));
    assert_eq!(said.get(1).map(|note| note.starts_with(LOST)), Some(true), "{said:?}");
    Ok(())
}

#[test]
fn damaged_details_of_a_contact_are_told_once_and_the_others_are_kept() -> Tested<()> {
    let msg = bare(&[]).with(known()).wide("", CLASS, "IPM.Contact").wide("", 0x3001, "Mara Quill");
    let msg =
        msg.wide("", 0x3A16, "Example Harbor Works").wide("", 0x800A, "4 Pier Road").wide("", 0x800B, "Mill Lane");
    let bytes = overstated(msg.build()?, "__substg1.0_800A001F")?;
    let read = own(overstated(bytes, "__substg1.0_3001001F")?)?;
    let kept = [field("company", "Example Harbor Works"), field("address", "Mill Lane")];
    assert_eq!(read.fields, kept);
    let sift_proto::readout::Body::Blocks(pieces) = read.body else { return Err("blocks".into()) };
    assert_eq!(pieces.iter().filter(|piece| piece.text.starts_with(LOST)).count(), 1, "{pieces:?}");
    Ok(())
}

#[test]
fn a_time_told_in_utc_says_so_in_its_line_and_one_on_its_own_clock_does_not() -> Tested<()> {
    let read = own(appointment(JANUARY, JANUARY).binary("", START_ZONE, &zone(&[zurich()])).build()?)?;
    let fields = vec![field("start", "2026-01-16T00:30:00"), field("end", "2026-01-15T23:30:00")];
    let line = "Start: 2026-01-16T00:30:00\nEnd: 2026-01-15T23:30:00 (UTC)";
    assert_eq!(read, letter("", fields, vec![paragraph(line)]));
    Ok(())
}

#[test]
fn a_start_before_1970_is_told_and_one_that_was_never_set_is_not() -> Tested<()> {
    let started = |start: Fixed| {
        let msg = bare(&[start]).with(known()).wide("", CLASS, "IPM.Appointment");
        own(msg.binary("", START_ZONE, &zone(&[zurich()])).build()?)
    };
    let told = |start: &str| letter("", vec![field("start", start)], vec![paragraph(&format!("Start: {start}"))]);
    assert_eq!(started(at_1601(START, BIRTHDAY))?, told("1958-01-12T00:00:00"));
    assert_eq!(started(at_1601(START, NEW_YEAR_OF_1958))?, told("1958-01-01T01:00:00"));
    assert_eq!(started(at_1601(START, 1))?, told("1601-01-01T01:00:01"));
    assert_eq!(started(at_1601(START, 0))?, letter("", Vec::new(), Vec::new()));
    let ended = bare(&[at_1601(END, 13 * 3_600)]).with(known()).wide("", CLASS, "IPM.Appointment").build()?;
    let line = vec![paragraph("End: 1601-01-01T13:00:00 (UTC)")];
    assert_eq!(own(ended)?, letter("", vec![field("end", "1601-01-01T13:00:00")], line));
    Ok(())
}
