use sift_core::text::Kind;
use sift_proto::readout::Readout;
use sift_testkit::seeded::Seeded;

use crate::mail_build::{field, letter, paragraph, piece, read_outlook};
use crate::mail_hostile::hostile;
use crate::mail_msg::bare;
use crate::msg_build::{
    EMBEDDED_HEADER, Msg, Recipient, SUBJECT, TOP_HEADER, embedded_at, named, number, standard_msg, time,
};
use crate::office::Tested;

const ROUNDS: usize = 200;
const DAY_AND_TIME: usize = 19;
pub(crate) const CLASS: u16 = 0x001A;
const COMPANY: u16 = 0x3A16;
const JOB: u16 = 0x3A17;
const PHONES: [u16; 8] = [0x3A08, 0x3A1B, 0x3A57, 0x3A1C, 0x3A09, 0x3A2F, 0x3A1A, 0x3A1F];
const CONTACT_NAME: u16 = 0x3001;
const MESSAGE_PAGE: u16 = 0x3FFD;
const APPOINTMENTS: u16 = 6;
const NAMED_BY_TEXT: u16 = APPOINTMENTS + 1;
const ADDRESSES: u16 = 8;
const TASKS: u16 = 10;
const OTHER_PLACE: u16 = 0x8000;
const WORDED_PLACE: u16 = 0x8001;
pub(crate) const START: u16 = 0x8002;
pub(crate) const END: u16 = 0x8003;
pub(crate) const PLACE: u16 = 0x8004;
pub(crate) const START_ZONE: u16 = 0x8005;
const END_ZONE: u16 = 0x8006;
const FIRST_ADDRESS: u16 = 0x8007;
const FIRST_SHOWN: u16 = 0x8008;
const SECOND_ADDRESS: u16 = 0x8009;
const WORK: u16 = 0x800A;
const HOME: u16 = 0x800B;
pub(crate) const STATE: u16 = 0x800C;
pub(crate) const DUE: u16 = 0x800D;
pub(crate) const DONE: u16 = 0x800E;
const KNOWN: [Naming; 15] = [
    Naming { number: 0x8208, kind: ADDRESSES },
    Naming { number: 0x8208, kind: NAMED_BY_TEXT },
    Naming { number: 0x820D, kind: APPOINTMENTS },
    Naming { number: 0x820E, kind: APPOINTMENTS },
    Naming { number: 0x8208, kind: APPOINTMENTS },
    Naming { number: 0x825E, kind: APPOINTMENTS },
    Naming { number: 0x825F, kind: APPOINTMENTS },
    Naming { number: 0x8083, kind: ADDRESSES },
    Naming { number: 0x8084, kind: ADDRESSES },
    Naming { number: 0x8093, kind: ADDRESSES },
    Naming { number: 0x801B, kind: ADDRESSES },
    Naming { number: 0x801A, kind: ADDRESSES },
    Naming { number: 0x8101, kind: TASKS },
    Naming { number: 0x8105, kind: TASKS },
    Naming { number: 0x811C, kind: TASKS },
];
pub(crate) const JANUARY: u64 = 1_768_519_800;
const JULY: u64 = 1_784_154_600;

struct Naming {
    number: u32,
    kind: u16,
}

struct Turn {
    month: u16,
    weekday: u16,
    week: u16,
    hour: u16,
}

pub(crate) struct Rule {
    year: u16,
    bias: i32,
    winter: Turn,
    summer: Turn,
}

const fn at(month: u16, weekday: u16, week: u16, hour: u16) -> Turn {
    Turn { month, weekday, week, hour }
}

pub(crate) const fn zurich() -> Rule {
    Rule { year: 1601, bias: -60, winter: at(10, 0, 5, 3), summer: at(3, 0, 5, 2) }
}

const fn sydney() -> Rule {
    Rule { year: 2008, bias: -600, winter: at(4, 0, 1, 3), summer: at(10, 0, 1, 2) }
}

const fn tokyo() -> Rule {
    Rule { year: 1601, bias: -540, winter: at(0, 0, 0, 0), summer: at(0, 0, 0, 0) }
}

fn turned(turn: &Turn) -> Vec<u8> {
    let parts = [0, turn.month, turn.weekday, turn.week, turn.hour, 0, 0, 0];
    parts.into_iter().flat_map(u16::to_le_bytes).collect()
}

pub(crate) fn zone(rules: &[Rule]) -> Vec<u8> {
    let mut bytes = vec![2, 1, 8, 0, 2, 0, 1, 0, 65, 0];
    bytes.extend(u16::try_from(rules.len()).unwrap_or(0).to_le_bytes());
    for rule in rules {
        bytes.extend([2, 1, 62, 0, 2, 0]);
        bytes.extend(rule.year.to_le_bytes());
        bytes.extend([0; 14]);
        bytes.extend([rule.bias, 0, -60].into_iter().flat_map(i32::to_le_bytes));
        bytes.extend(turned(&rule.winter));
        bytes.extend(turned(&rule.summer));
    }
    bytes
}

pub(crate) fn known() -> Msg {
    listed(&entries())
}

fn entries() -> Vec<u8> {
    let mut entries = Vec::new();
    for (place, naming) in (0_u16..).zip(&KNOWN) {
        entries.extend(naming.number.to_le_bytes());
        entries.extend(naming.kind.to_le_bytes());
        entries.extend(place.to_le_bytes());
    }
    entries
}

fn listed(entries: &[u8]) -> Msg {
    let set = |first: u8| [first, 0x20, 6, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    let storage = "/__nameid_version1.0";
    Msg::new().binary(storage, 0x0002, &[set(2), set(4), set(3)].concat()).binary(storage, 0x0003, entries)
}

pub(crate) fn appointment(start: u64, end: u64) -> Msg {
    bare(&[time(START, start), time(END, end)]).with(known()).wide("", CLASS, "IPM.Appointment")
}

pub(crate) fn told(lines: &[&str]) -> Vec<Readout> {
    let fields = lines.iter().filter_map(|line| line.split_once(": "));
    let fields = fields.map(|(label, value)| field(&label.to_lowercase(), value.trim_end_matches(" (UTC)"))).collect();
    let words = if lines.is_empty() { Vec::new() } else { vec![paragraph(&lines.join("\n"))] };
    vec![letter("", fields, words)]
}

fn started(definition: &[u8], start: u64) -> Tested<String> {
    let read = read_outlook(appointment(start, start).binary("", START_ZONE, definition).build()?)?;
    let fields = &read.first().ok_or("a message")?.fields;
    Ok(fields.iter().find(|field| field.name == "start").ok_or("a start")?.value.clone())
}

#[test]
fn an_appointment_gives_its_start_and_end_on_its_own_clock_and_its_place() -> Tested<()> {
    let msg = appointment(JANUARY, JANUARY + 3_600)
        .wide("", PLACE, " Pier 4, Example Harbor\0")
        .wide("", OTHER_PLACE, "of another set")
        .wide("", WORDED_PLACE, "named by a text")
        .binary("", START_ZONE, &zone(&[zurich()]))
        .binary("", END_ZONE, &zone(&[tokyo()]));
    let expected = told(&["Start: 2026-01-16T00:30:00", "End: 2026-01-16T09:30:00", "Place: Pier 4, Example Harbor"]);
    assert_eq!(read_outlook(msg.build()?)?, expected);
    Ok(())
}

#[test]
fn a_start_follows_the_summer_time_of_its_zone_north_and_south_of_the_equator() -> Tested<()> {
    let mut starts = Vec::new();
    for rule in [zurich, sydney, tokyo] {
        for start in [JANUARY, JULY] {
            starts.push(started(&zone(&[rule()]), start)?);
        }
    }
    let expected = [
        "2026-01-16T00:30:00",
        "2026-07-16T00:30:00",
        "2026-01-16T10:30:00",
        "2026-07-16T08:30:00",
        "2026-01-16T08:30:00",
        "2026-07-16T07:30:00",
    ];
    assert_eq!(starts, expected);
    Ok(())
}

#[test]
fn the_clock_turns_in_the_second_its_zone_says() -> Tested<()> {
    let mut turns = Vec::new();
    for (rule, turn) in
        [(zurich(), 1_774_746_000), (zurich(), 1_792_890_000), (sydney(), 1_775_318_400), (sydney(), 1_791_043_200)]
    {
        let definition = zone(&[rule]);
        turns.push([started(&definition, turn - 1)?, started(&definition, turn)?]);
    }
    let expected = [
        ["2026-03-29T01:59:59", "2026-03-29T03:00:00"],
        ["2026-10-25T02:59:59", "2026-10-25T02:00:00"],
        ["2026-04-05T02:59:59", "2026-04-05T02:00:00"],
        ["2026-10-04T01:59:59", "2026-10-04T03:00:00"],
    ];
    assert_eq!(turns, expected);
    Ok(())
}

#[test]
fn a_zone_with_several_rules_uses_the_latest_that_has_begun_or_else_the_first() -> Tested<()> {
    let later = |year| Rule { year, ..tokyo() };
    assert_eq!(started(&zone(&[zurich(), later(2027), later(2030)]), JANUARY)?, "2026-01-16T00:30:00");
    assert_eq!(started(&zone(&[later(2026), zurich()]), JANUARY)?, "2026-01-16T08:30:00");
    assert_eq!(started(&zone(&[later(2027), Rule { year: 2028, ..zurich() }]), JANUARY)?, "2026-01-16T08:30:00");
    Ok(())
}

#[test]
fn a_zone_that_cannot_be_followed_leaves_the_start_in_utc() -> Tested<()> {
    let whole = zone(&[zurich()]);
    let mut dated = whole.clone();
    if let Some(year) = dated.get_mut(46) {
        *year = 1;
    }
    let mut far = whole.clone();
    if let Some(size) = far.get_mut(3) {
        *size = 0xFF;
    }
    let cut = whole.get(..60).ok_or("a zone")?.to_vec();
    for definition in [Vec::new(), vec![2, 1, 8], zone(&[]), dated, far, cut] {
        assert_eq!(started(&definition, JANUARY)?, "2026-01-15T23:30:00", "{definition:?}");
    }
    Ok(())
}

#[test]
fn a_contact_gives_its_name_job_company_phones_and_addresses() -> Tested<()> {
    let numbered = PHONES
        .iter()
        .zip(1_u32..)
        .fold(Msg::new(), |msg, (id, number)| msg.wide("", *id, &format!("+41 44 555 01 0{number}")));
    let msg = bare(&[])
        .with(known())
        .wide("", CLASS, "IPM.Contact")
        .wide("", CONTACT_NAME, "Mara Quill")
        .wide("", COMPANY, "Example Harbor Works")
        .wide("", JOB, "Harbor master")
        .with(numbered)
        .wide("", FIRST_ADDRESS, "/o=Example/cn=Recipients/cn=mara")
        .wide("", FIRST_SHOWN, "mara@example.org")
        .wide("", SECOND_ADDRESS, "quill@example.com")
        .wide("", WORK, "4 Pier Road\r\n\r\nNorthvale  01234\r\n")
        .wide("", HOME, "9 Mill Lane");
    let expected = [
        "Name: Mara Quill",
        "Job: Harbor master",
        "Company: Example Harbor Works",
        "Email: mara@example.org",
        "Email: quill@example.com",
        "Phone: +41 44 555 01 01",
        "Phone: +41 44 555 01 02",
        "Phone: +41 44 555 01 03",
        "Phone: +41 44 555 01 04",
        "Phone: +41 44 555 01 05",
        "Phone: +41 44 555 01 06",
        "Phone: +41 44 555 01 07",
        "Phone: +41 44 555 01 08",
        "Address: 4 Pier Road, Northvale  01234",
        "Address: 9 Mill Lane",
    ];
    assert_eq!(read_outlook(msg.build()?)?, told(&expected));
    Ok(())
}

#[test]
fn a_meeting_request_and_a_class_of_ones_own_give_a_place_and_other_messages_none() -> Tested<()> {
    let placed =
        |class: &str| read_outlook(bare(&[]).with(known()).wide("", CLASS, class).wide("", PLACE, "Pier 4").build()?);
    for class in ["IPM.Schedule.Meeting.Request", "ipm.appointment.harbor", "IPM.Appointment"] {
        assert_eq!(placed(class)?, told(&["Place: Pier 4"]), "{class}");
    }
    for class in ["IPM.Note", "IPM.AppointmentBook", "IPM.Contact", "IPM", ""] {
        assert_eq!(placed(class)?, told(&[]), "{class}");
    }
    Ok(())
}

#[test]
fn an_appointment_without_the_list_of_names_is_read_without_details() -> Tested<()> {
    let msg = bare(&[time(START, JANUARY)]).wide("", CLASS, "IPM.Appointment").wide("", PLACE, "Pier 4");
    assert_eq!(read_outlook(msg.build()?)?, told(&[]));
    Ok(())
}

#[test]
fn an_appointment_attached_to_a_message_finds_its_details_by_the_names_of_the_outer_one() -> Tested<()> {
    let inner = embedded_at("", 0);
    let msg = standard_msg("", TOP_HEADER)
        .with(known())
        .attachment("", 0, &named("Tour"))
        .fixed(&inner, EMBEDDED_HEADER, &[time(START, JANUARY)])
        .wide(&inner, CLASS, "IPM.Appointment")
        .wide(&inner, SUBJECT, "Tour")
        .wide(&inner, PLACE, "Pier 4");
    let expected = letter(
        "Tour.msg",
        vec![field("subject", "Tour"), field("start", "2026-01-15T23:30:00"), field("place", "Pier 4")],
        vec![piece(Kind::Heading(1), "Tour"), paragraph("Start: 2026-01-15T23:30:00 (UTC)\nPlace: Pier 4")],
    );
    assert_eq!(read_outlook(msg.build()?)?.last(), Some(&expected));
    Ok(())
}

#[test]
fn a_place_in_a_set_that_is_not_read_is_named_in_a_note() -> Tested<()> {
    let msg = bare(&[number(MESSAGE_PAGE, 1361)]).with(known()).wide("", CLASS, "IPM.Appointment").narrow(
        "",
        PLACE,
        b"\xD0\x65",
    );
    let note = "The place, name or address of this message is written in the code page 1361, which is not read: open the message in a mail program to read it";
    assert_eq!(read_outlook(msg.build()?)?, vec![letter("", Vec::new(), vec![paragraph(note)])]);
    Ok(())
}

#[test]
fn a_hostile_zone_or_list_of_names_leaves_the_appointment_to_be_read() -> Tested<()> {
    let mut random = Seeded::new(0x7a03);
    let valid = zone(&[zurich(), sydney()]);
    for round in 0..ROUNDS {
        let start = started(&hostile(&mut random, round, &valid), JULY)?;
        assert_eq!(start.len(), DAY_AND_TIME, "{round}: {start}");
        let names = listed(&hostile(&mut random, round, &entries()));
        let msg = bare(&[time(START, JULY)]).with(names).wide("", CLASS, "IPM.Appointment").wide("", SUBJECT, "Tour");
        let read = read_outlook(msg.build()?)?;
        assert_eq!(read.first().and_then(|own| own.fields.first()), Some(&field("subject", "Tour")), "{round}");
    }
    Ok(())
}

#[test]
fn the_times_of_a_meeting_come_before_the_many_who_are_asked_to_it() -> Tested<()> {
    let guest = Recipient { name: "Mara", smtp: "mara@example.org", kind: Some(1) };
    let asked =
        (0..40).fold(appointment(JANUARY, JANUARY + 3_600), |meeting, index| meeting.recipient("", index, &guest));
    let read = read_outlook(asked.build()?)?;
    let names: Vec<&str> = read.iter().flat_map(|one| &one.fields).map(|field| field.name.as_str()).collect();
    let before: Vec<&str> = names.iter().copied().take_while(|name| *name != "to").collect();
    assert_eq!(before, ["start", "end"]);
    assert_eq!(names.iter().filter(|name| **name == "to").count(), 32);
    Ok(())
}
