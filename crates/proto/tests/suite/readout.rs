use sift_core::fields::FieldValue;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_proto::block::{MOST_BLOCK_BYTES, Piece};
use sift_proto::message::Message;
use sift_proto::page::{PageToRead, ReadingCause};
use sift_proto::readout::{
    Body, MOST_RAW, MOST_READ_FIELDS, MOST_READ_NAME, MOST_READOUTS, Readout, read_readouts, sound, write_readouts,
};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn piece(text: &str) -> Piece {
    Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }
}

fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

fn named(name: &str, body: Body) -> Readout {
    Readout { name: name.to_owned(), fields: Vec::new(), body, to_read: Vec::new() }
}

fn every_body() -> Vec<Readout> {
    vec![
        Readout {
            name: "gr\u{fc}\u{df}e/\u{4e2d}\u{6587} \u{1f600}.md".to_owned(),
            fields: vec![field("title", "\u{fc}ber"), field("tags", "a, b")],
            body: Body::Blocks(vec![
                Piece { kind: Kind::Heading(3), text: "Head".to_owned(), place: Some(Place::Page(2)), marked: true },
                piece("caf\u{e9}"),
            ]),
            to_read: vec![
                PageToRead { number: 2, cause: ReadingCause::Unseen },
                PageToRead { number: 7, cause: ReadingCause::Garbled },
            ],
        },
        named("raw.txt", Body::Raw(vec![0, 255, 10, 13])),
        named("empty.bin", Body::Raw(Vec::new())),
        named("gone.docx", Body::Refused("it is damaged".to_owned())),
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
    let body = match seeded.below(3) {
        0 => Body::Blocks((0..seeded.below(3)).map(|_| piece(&seeded.words(3))).collect()),
        1 => {
            let size = usize::try_from(seeded.below(40)).unwrap_or(0);
            Body::Raw(seeded.bytes(size))
        }
        _ => Body::Refused(seeded.words(3)),
    };
    Readout { name, fields, body, to_read: Vec::new() }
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
        Readout { name: String::new(), fields: Vec::new(), body: Body::Blocks(blocks.clone()), to_read: Vec::new() }
    );
    assert_eq!(Readout::whole(blocks), vec![one]);
}

#[test]
fn an_unknown_body_tag_is_refused() {
    for tag in [3_u8, 4, 100, 255] {
        let mut writer = Writer::default();
        writer.number(1);
        writer.text("name");
        writer.number(0);
        writer.byte(tag);
        writer.number(0);
        assert_eq!(read(&writer.finish()), Err(Damaged), "tag {tag}");
    }
}

#[test]
fn a_readout_count_beyond_the_bound_is_refused() {
    let mut writer = Writer::default();
    writer.number(MOST_READOUTS + 1);
    assert_eq!(read(&writer.finish()), Err(Damaged));
}

#[test]
fn a_field_count_beyond_the_bound_is_refused() {
    let mut writer = Writer::default();
    writer.number(1);
    writer.text("name");
    writer.number(MOST_READ_FIELDS + 1);
    assert_eq!(read(&writer.finish()), Err(Damaged));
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
    assert_eq!(read(&bytes).map(|readouts| readouts.len()), Ok(5));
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
    Ok(())
}

#[test]
fn sound_accepts_exactly_the_reason_length_and_refuses_one_more() -> Tested {
    let most = usize::try_from(MOST_READ_NAME)?;
    assert!(sound(&[named("a", Body::Refused("r".repeat(most)))]));
    assert!(!sound(&[named("a", Body::Refused("r".repeat(most + 1)))]));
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
    assert!(!sound(&[Readout::of(vec![piece("a")]), Readout::of(vec![piece(&long)])]));
    Ok(())
}
