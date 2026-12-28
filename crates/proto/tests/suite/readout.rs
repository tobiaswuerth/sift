use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::page::{PageToRead, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_proto::block::{MOST_BLOCK_BYTES, MOST_BLOCKS, Piece};
use sift_proto::converting::Message;
use sift_proto::page::{MOST_FIGURES_A_FILE, MOST_PAGES};
use sift_proto::readout::{
    Body, MOST_RAW, MOST_READ_FIELDS, MOST_READ_NAME, MOST_READOUTS, Readout, read_readouts, sound, write_readouts,
};
use sift_proto::stream::frame;
use sift_proto::wired::Wired;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn piece(text: &str) -> Piece {
    Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }
}

fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

fn named(name: &str, body: Body) -> Readout {
    Readout { name: name.to_owned(), fields: Vec::new(), body, to_read: Vec::new(), source: None }
}

pub(crate) fn every_body() -> Vec<Readout> {
    vec![
        Readout {
            name: "gr\u{fc}\u{df}e/\u{4e2d}\u{6587} \u{1f600}.md".to_owned(),
            fields: vec![field("title", "\u{fc}ber"), field("tags", "a, b")],
            body: Body::Blocks(vec![
                Piece { kind: Kind::Heading(3), text: "Head".to_owned(), place: Some(Place::Page(2)), marked: true },
                piece("caf\u{e9}"),
            ]),
            to_read: vec![PageToRead::whole(2, ReadingCause::Unseen), PageToRead::whole(7, ReadingCause::Garbled)],
            source: Some(ContentHash::of(b"the bytes of a file")),
        },
        named("raw.txt", Body::Raw(vec![0, 255, 10, 13])),
        named("empty.bin", Body::Raw(Vec::new())),
        named("gone.docx", Body::Refused("it is damaged".to_owned())),
        named("late.pdf", Body::Unread("its library is not there yet".to_owned())),
        named("", Body::Blocks(Vec::new())),
    ]
}

fn written(readouts: &[Readout]) -> Vec<u8> {
    let mut writer = Writer::default();
    write_readouts(&mut writer, readouts);
    writer.finish()
}

fn read(bytes: &[u8]) -> Result<Vec<Readout>, Damaged> {
    read_readouts(&mut Reader::new(bytes))
}

fn drawn(seeded: &mut Seeded) -> Readout {
    let name = if seeded.below(3) == 0 { String::new() } else { format!("{}.\u{e9}{}", seeded.word(), seeded.word()) };
    let count = seeded.below(4);
    let fields = (0..count).map(|_| field(seeded.word(), &seeded.words(2))).collect();
    let body = match seeded.below(4) {
        0 => Body::Blocks((0..seeded.below(3)).map(|_| piece(&seeded.words(3))).collect()),
        1 => {
            let size = usize::try_from(seeded.below(40)).unwrap_or(0);
            Body::Raw(seeded.bytes(size))
        }
        2 => Body::Refused(seeded.words(3)),
        _ => Body::Unread(seeded.words(3)),
    };
    let source = (seeded.below(2) == 0).then(|| ContentHash::of(&seeded.bytes(8)));
    Readout { name, fields, body, to_read: Vec::new(), source }
}

#[test]
fn readouts_of_every_body_kind_survive_writing_and_reading() {
    let readouts = every_body();
    assert_eq!(read(&written(&readouts)), Ok(readouts));
}

#[test]
fn readouts_of_every_body_kind_survive_inside_a_message() -> Tested {
    let message = Message::Readouts { id: 9, readouts: every_body() };
    assert_eq!(Message::decode(&message.encode())?, message);
    Ok(())
}

#[test]
fn no_readouts_at_all_survive() {
    assert_eq!(read(&written(&[])), Ok(Vec::new()));
}

#[test]
fn random_readouts_survive_writing_reading_and_messages() -> Tested {
    let mut seeded = Seeded::new(41);
    for _ in 0..200 {
        let count = seeded.below(5);
        let readouts: Vec<Readout> = (0..count).map(|_| drawn(&mut seeded)).collect();
        assert!(sound(&readouts));
        assert_eq!(read(&written(&readouts)).as_ref(), Ok(&readouts));
        let message = Message::Readouts { id: seeded.draw(), readouts };
        assert_eq!(Message::decode(&message.encode())?, message);
    }
    Ok(())
}

#[test]
fn of_and_whole_make_unnamed_readouts_of_blocks() {
    let blocks = vec![piece("one"), piece("two")];
    let one = Readout::of(blocks.clone());
    assert_eq!(
        one,
        Readout {
            name: String::new(),
            fields: Vec::new(),
            body: Body::Blocks(blocks.clone()),
            to_read: Vec::new(),
            source: None
        }
    );
    assert_eq!(Readout::whole(blocks), vec![one]);
}

#[test]
fn an_unknown_body_tag_is_refused() {
    let tagged = |tag: u8| {
        let mut writer = Writer::default();
        writer.number(1);
        writer.text("name");
        writer.number(0);
        writer.byte(tag);
        writer.number(0);
        writer.byte(0);
        writer.number(0);
        read(&writer.finish())
    };
    assert_eq!(tagged(3), Ok(vec![named("name", Body::Unread(String::new()))]));
    for tag in [4_u8, 100, 255] {
        assert_eq!(tagged(tag), Err(Damaged), "tag {tag}");
    }
}

#[test]
fn an_unknown_source_tag_and_a_source_cut_short_are_refused() {
    let whole = written(&[Readout { source: Some(ContentHash::of(b"a file")), ..named("a", Body::Raw(Vec::new())) }]);
    let tag = whole.len().saturating_sub(34);
    assert_eq!(whole.get(tag), Some(&1));
    for unknown in [2_u8, 100, 255] {
        let mut other = whole.clone();
        other.splice(tag..=tag, [unknown]);
        assert_eq!(read(&other), Err(Damaged), "tag {unknown}");
    }
    assert_eq!(read(whole.get(..whole.len().saturating_sub(2)).unwrap_or_default()), Err(Damaged));
}

#[test]
fn a_readout_count_beyond_the_bound_is_refused_and_one_of_the_bound_is_read() -> Tested {
    let empty = |count: u64| usize::try_from(count).map(|count| vec![named("", Body::Raw(Vec::new())); count]);
    assert_eq!(read(&written(&empty(MOST_READOUTS)?)), Ok(empty(MOST_READOUTS)?));
    assert_eq!(read(&written(&empty(MOST_READOUTS + 1)?)), Err(Damaged));
    Ok(())
}

#[test]
fn a_field_count_beyond_the_bound_is_refused_and_one_of_the_bound_is_read() {
    let fielded = |count: u64| blocks_of(with_fields(count, "n", "v"));
    assert_eq!(read(&written(&fielded(MOST_READ_FIELDS))), Ok(fielded(MOST_READ_FIELDS)));
    assert_eq!(read(&written(&fielded(MOST_READ_FIELDS + 1))), Err(Damaged));
}

#[test]
fn a_name_beyond_the_bound_is_refused_and_one_of_the_bound_is_read() -> Tested {
    let bound = usize::try_from(MOST_READ_NAME)?;
    let whole = vec![named(&"n".repeat(bound), Body::Blocks(Vec::new()))];
    assert_eq!(read(&written(&whole)), Ok(whole));
    let beyond = [named(&"n".repeat(bound + 1), Body::Blocks(Vec::new()))];
    assert_eq!(read(&written(&beyond)), Err(Damaged));
    Ok(())
}

#[test]
fn text_that_is_not_utf8_is_refused_in_a_name_a_field_and_a_reason() {
    let mut name = Writer::default();
    name.number(1);
    name.bytes(&[0xc3, 0x28]);
    assert_eq!(read(&name.finish()), Err(Damaged));
    let mut field = Writer::default();
    field.number(1);
    field.text("n");
    field.number(1);
    field.bytes(&[0xff]);
    assert_eq!(read(&field.finish()), Err(Damaged));
    let mut reason = Writer::default();
    reason.number(1);
    reason.text("n");
    reason.number(0);
    reason.byte(2);
    reason.bytes(&[0xc3, 0x28]);
    assert_eq!(read(&reason.finish()), Err(Damaged));
}

#[test]
fn bytes_that_end_early_are_refused_at_every_position() {
    let bytes = written(&every_body());
    assert_eq!(read(&bytes).map(|readouts| readouts.len()), Ok(6));
    for cut in 0..bytes.len() {
        assert_eq!(read(bytes.get(..cut).unwrap_or_default()), Err(Damaged), "cut at {cut}");
    }
}

fn blocks_of(readout: Readout) -> Vec<Readout> {
    vec![readout]
}

fn with_fields(count: u64, name: &str, value: &str) -> Readout {
    Readout {
        name: String::new(),
        fields: (0..count).map(|_| field(name, value)).collect(),
        body: Body::Blocks(Vec::new()),
        to_read: Vec::new(),
        source: None,
    }
}

#[test]
fn sound_accepts_exactly_the_readout_and_field_counts_and_refuses_one_more() -> Tested {
    let most = usize::try_from(MOST_READOUTS)?;
    assert!(sound(&vec![Readout::of(Vec::new()); most]));
    assert!(!sound(&vec![Readout::of(Vec::new()); most + 1]));
    assert!(sound(&blocks_of(with_fields(MOST_READ_FIELDS, "n", "v"))));
    assert!(!sound(&blocks_of(with_fields(MOST_READ_FIELDS + 1, "n", "v"))));
    Ok(())
}

#[test]
fn sound_accepts_exactly_the_name_lengths_and_refuses_one_more() -> Tested {
    let most = usize::try_from(MOST_READ_NAME)?;
    let long = |count: usize| "x".repeat(count);
    assert!(sound(&[named(&long(most), Body::Blocks(Vec::new()))]));
    assert!(!sound(&[named(&long(most + 1), Body::Blocks(Vec::new()))]));
    assert!(sound(&blocks_of(with_fields(1, &long(most), "v"))));
    assert!(!sound(&blocks_of(with_fields(1, &long(most + 1), "v"))));
    assert!(sound(&blocks_of(with_fields(1, "n", &long(most)))));
    assert!(!sound(&blocks_of(with_fields(1, "n", &long(most + 1)))));
    let mixed = vec![field("n", "v"), field("n", &long(most + 1))];
    assert!(!sound(&blocks_of(Readout { fields: mixed, ..Readout::of(Vec::new()) })));
    Ok(())
}

#[test]
fn sound_accepts_exactly_the_reason_length_and_refuses_one_more() -> Tested {
    let most = usize::try_from(MOST_READ_NAME)?;
    for body in [Body::Refused, Body::Unread] {
        assert!(sound(&[named("a", body("r".repeat(most)))]));
        assert!(!sound(&[named("a", body("r".repeat(most + 1)))]));
    }
    Ok(())
}

#[test]
fn sound_accepts_exactly_the_raw_bytes_and_refuses_one_more() -> Tested {
    let mut readout = named("big.bin", Body::Raw(vec![0; usize::try_from(MOST_RAW)? + 1]));
    assert!(!sound(std::slice::from_ref(&readout)));
    if let Body::Raw(bytes) = &mut readout.body {
        bytes.pop();
    }
    assert!(sound(std::slice::from_ref(&readout)));
    Ok(())
}

#[test]
fn sound_refuses_blocks_that_do_not_fit() -> Tested {
    let long = "x".repeat(usize::try_from(MOST_BLOCK_BYTES)? + 1);
    assert!(!sound(&Readout::whole(vec![piece(&long)])));
    assert!(sound(&Readout::whole(vec![piece("short")])));
    assert!(!sound(&Readout::whole(vec![piece("short"), piece(&long)])));
    assert!(!sound(&[Readout::of(vec![piece("a")]), Readout::of(vec![piece(&long)])]));
    Ok(())
}

const MOST_VIEWS: u32 = MOST_PAGES + MOST_FIGURES_A_FILE;

fn pieces(count: usize) -> Readout {
    Readout::of(vec![piece(""); count])
}

fn pages(count: u32) -> Readout {
    let to_read = (1..=count).map(|number| PageToRead::whole(number, ReadingCause::Unseen)).collect();
    Readout { to_read, ..Readout::of(Vec::new()) }
}

#[test]
fn sound_bounds_the_pieces_and_pages_of_a_whole_message_and_not_of_each_readout_alone() -> Tested {
    let half = usize::try_from(MOST_BLOCKS)? / 2;
    assert!(sound(&[pieces(half), pieces(half)]));
    assert!(!sound(&[pieces(half), pieces(half + 1)]));
    assert!(sound(&[pages(MOST_VIEWS / 2), pages(MOST_VIEWS / 2)]));
    assert!(!sound(&[pages(MOST_VIEWS / 2), pages(MOST_VIEWS / 2 + 1)]));
    Ok(())
}

#[test]
fn sound_refuses_a_message_too_large_to_send_although_each_of_its_parts_fits() -> Tested {
    let raw = |count: usize| vec![named("big.bin", Body::Raw(vec![0; usize::try_from(MOST_RAW).unwrap_or(0)])); count];
    let sendable = raw(3);
    assert!(sound(&sendable));
    let framed = frame(&mut std::io::sink(), &Message::Readouts { id: 1, readouts: sendable });
    assert_eq!(framed.map_err(|error| error.to_string()), Ok(()));
    assert!(!sound(&raw(4)));
    let name = "n".repeat(usize::try_from(MOST_BLOCK_BYTES)?);
    let sheet = Piece {
        kind: Kind::Paragraph,
        text: String::new(),
        place: Some(Place::Sheet { name, first: 1, last: 1 }),
        marked: false,
    };
    assert!(sound(&[Readout::of(vec![sheet.clone(); 128])]));
    assert!(!sound(&[Readout::of(vec![sheet; 260])]));
    Ok(())
}

#[test]
fn a_reader_refuses_what_sound_refuses_in_a_field_a_reason_and_raw_bytes() -> Tested {
    let most = usize::try_from(MOST_READ_NAME)?;
    let cases = [
        |length: usize| blocks_of(with_fields(1, &"x".repeat(length), "v")),
        |length: usize| blocks_of(with_fields(1, "n", &"x".repeat(length))),
        |length: usize| vec![named("a", Body::Refused("x".repeat(length)))],
        |length: usize| vec![named("a", Body::Unread("x".repeat(length)))],
    ];
    for case in cases {
        assert_eq!(read(&written(&case(most + 1))), Err(Damaged));
        assert_eq!(read(&written(&case(most))), Ok(case(most)));
    }
    let mut raw = named("big.bin", Body::Raw(vec![0; usize::try_from(MOST_RAW)? + 1]));
    assert_eq!(read(&written(std::slice::from_ref(&raw))), Err(Damaged));
    if let Body::Raw(bytes) = &mut raw.body {
        bytes.pop();
    }
    assert_eq!(read(&written(std::slice::from_ref(&raw))).map(|found| found.len()), Ok(1));
    Ok(())
}

#[test]
fn a_reader_refuses_more_pieces_or_pages_in_one_message_than_sound_allows() -> Tested {
    let half = usize::try_from(MOST_BLOCKS)? / 2;
    assert_eq!(read(&written(&[pieces(half), pieces(half)])).map(|found| found.len()), Ok(2));
    assert_eq!(read(&written(&[pieces(half), pieces(half + 1)])), Err(Damaged));
    assert_eq!(read(&written(&[pages(MOST_VIEWS / 2), pages(MOST_VIEWS / 2)])).map(|found| found.len()), Ok(2));
    assert_eq!(read(&written(&[pages(MOST_VIEWS / 2), pages(MOST_VIEWS / 2 + 1)])), Err(Damaged));
    Ok(())
}
