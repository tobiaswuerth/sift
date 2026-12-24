use sift_core::hash::ContentHash;
use sift_core::page::PageView;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::wire::{Damaged, Writer};
use sift_proto::block::Piece;
use sift_proto::block::{MOST_BLOCK_BYTES, MOST_BLOCKS};
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::message::{Message, Model, ModelWork, Sent, Ticket, Timing, TimingShape};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::reading::PageMessage;
use sift_proto::readout::Readout;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST_ROWS: u64 = 1 << 16;

fn floats(seeded: &mut Seeded, count: u64) -> Result<Vec<f32>, std::num::TryFromIntError> {
    (0..count).map(|_| Ok(f32::from(u16::try_from(seeded.below(60_000))?) / 7.0 - 4000.0)).collect()
}

fn rows(seeded: &mut Seeded, count: u64, longest: u64) -> Result<Vec<Vec<u32>>, std::num::TryFromIntError> {
    (0..count)
        .map(|_| {
            let length = seeded.below(longest.saturating_add(1));
            (0..length).map(|_| u32::try_from(seeded.below(u64::from(u32::MAX) + 1))).collect()
        })
        .collect()
}

fn call(seeded: &mut Seeded) -> Result<Ticket, std::num::TryFromIntError> {
    Ok(Ticket { id: seeded.draw(), urgent: seeded.below(2) == 1, budget_ms: u32::try_from(seeded.below(1 << 32))? })
}

fn text(seeded: &mut Seeded) -> String {
    let count = seeded.below(5);
    let words = seeded.words(count);
    if seeded.below(2) == 0 { words } else { format!("{words} \u{fc}ber \u{4e2d}\u{6587} \u{1f600}") }
}

fn timing(seeded: &mut Seeded) -> Result<Timing, std::num::TryFromIntError> {
    let count = seeded.below(4);
    let mut shapes = Vec::new();
    for _ in 0..count {
        shapes.push(TimingShape {
            rows: u32::try_from(seeded.below(64))?.saturating_add(1),
            tokens: u32::try_from(seeded.below(256))?.saturating_add(1),
            micros: u32::try_from(seeded.below(100_000))?.saturating_add(1),
        });
    }
    Ok(Timing { shapes })
}

fn model(seeded: &mut Seeded) -> Result<Model, std::num::TryFromIntError> {
    Ok(Model {
        front: ContentHash::of(&seeded.bytes(8)),
        weights: ContentHash::of(&seeded.bytes(8)),
        width: u32::try_from(seeded.below(5000))?,
        most_tokens: u32::try_from(seeded.below(9000))?,
        most_rows: u32::try_from(seeded.below(1 << 32))?,
        work: if seeded.below(2) == 1 { ModelWork::Ranks } else { ModelWork::Embeds },
        device: text(seeded),
        timing: timing(seeded)?,
    })
}

fn place(seeded: &mut Seeded) -> Option<Place> {
    match seeded.below(4) {
        0 => None,
        1 => Some(Place::Page(u32::try_from(seeded.below(10_000)).unwrap_or(1))),
        2 => Some(Place::Slide(u32::try_from(seeded.below(1_000)).unwrap_or(1))),
        _ => {
            let word = seeded.word();
            let number = seeded.below(100);
            let first = u32::try_from(number).unwrap_or(0).saturating_add(1);
            Some(Place::Sheet { name: format!("{word}{number}"), first, last: first.saturating_mul(2) })
        }
    }
}

const fn sheet(name: String) -> Place {
    Place::Sheet { name, first: 1, last: 1 }
}

fn blocks(seeded: &mut Seeded) -> Vec<Piece> {
    let kinds = [Kind::Paragraph, Kind::Code, Kind::Item, Kind::Table, Kind::Heading(1), Kind::Heading(6)];
    let count = seeded.below(4);
    (0..count)
        .map(|_| {
            let kind = kinds.get(usize::try_from(seeded.below(6)).unwrap_or(0)).copied().unwrap_or(Kind::Paragraph);
            Piece { kind, text: text(seeded), place: place(seeded), marked: seeded.below(2) == 1 }
        })
        .collect()
}

fn drawn(seeded: &mut Seeded) -> Result<Message, std::num::TryFromIntError> {
    Ok(match seeded.below(17) {
        0 => Message::Hello {
            version: u32::try_from(seeded.below(1 << 32))?,
            token: text(seeded),
            allowance: Some(seeded.draw()),
        },
        1 => Message::Ready(model(seeded)?),
        2 => Message::Encode { call: call(seeded)?, rows: rows(seeded, 6, 20)? },
        3 => Message::Vectors { id: seeded.draw(), width: 3, values: floats(seeded, 12)? },
        4 => Message::Rank { call: call(seeded)?, pairs: rows(seeded, 4, 20)? },
        5 => Message::Scores { id: seeded.draw(), values: floats(seeded, 5)? },
        6 => Message::Failed { id: seeded.draw(), reason: text(seeded) },
        7 => Message::Convert {
            call: call(seeded)?,
            name: text(seeded),
            sent: Sent::Bytes(seeded.bytes(8)),
            terms: ReadTerms { after: InnerPlace::default().inner(3), unread: vec![text(seeded)] },
        },
        8 => Message::Readouts { id: seeded.draw(), readouts: Readout::whole(blocks(seeded)) },
        9 => Message::Refused { id: seeded.draw(), reason: text(seeded) },
        10 => Message::Draw {
            call: call(seeded)?,
            name: text(seeded),
            sent: Sent::Bytes(seeded.bytes(8)),
            wanted: PagesWanted {
                within: text(seeded),
                pages: [1, 4, 300].map(PageView::whole).to_vec(),
                longest: 1540,
            },
        },
        11 => Message::Drawn {
            id: seeded.draw(),
            page: DrawnPage { number: 4, part: 0, width: 2, height: 3, pixels: seeded.bytes(18) },
        },
        12 => Message::Undrawn { id: seeded.draw(), number: 300, part: 0, reason: text(seeded) },
        13 => Message::Reading { id: seeded.draw(), path: text(seeded), place: InnerPlace::default().inner(2) },
        14 => Message::Part {
            id: seeded.draw(),
            place: InnerPlace::default().inner(1).inner(0),
            readout: Readout::of(blocks(seeded)),
        },
        15 => Message::Page(PageMessage::TakeBack { id: seeded.draw() }),
        _ => Message::Bye,
    })
}

fn every_kind() -> Result<Vec<Message>, std::num::TryFromIntError> {
    let mut seeded = Seeded::new(5);
    let mut found = Vec::new();
    while found.len() < 17 {
        let next = drawn(&mut seeded)?;
        if !found.iter().any(|held| std::mem::discriminant(held) == std::mem::discriminant(&next)) {
            found.push(next);
        }
    }
    Ok(found)
}

#[test]
fn every_kind_of_message_survives_encoding_and_decoding() -> Tested {
    for message in every_kind()? {
        assert_eq!(Message::decode(&message.encode())?, message);
    }
    Ok(())
}

#[test]
fn random_messages_survive_encoding_and_decoding() -> Tested {
    let mut seeded = Seeded::new(77);
    for _ in 0..300 {
        let message = drawn(&mut seeded)?;
        assert_eq!(Message::decode(&message.encode())?, message);
    }
    Ok(())
}

#[test]
fn empty_extreme_and_large_payloads_survive() -> Tested {
    let call = Ticket { id: u64::MAX, urgent: true, budget_ms: u32::MAX };
    let mut seeded = Seeded::new(3);
    let large = rows(&mut seeded, 40, 5000)?;
    let asked = |name: &str, sent| Message::Convert { call, name: name.to_owned(), sent, terms: ReadTerms::default() };
    let cases = [
        Message::Encode { call, rows: Vec::new() },
        Message::Encode { call, rows: vec![Vec::new(), vec![u32::MAX, 0], Vec::new()] },
        Message::Rank { call: Ticket { urgent: false, ..call }, pairs: large },
        Message::Vectors { id: 0, width: u32::MAX, values: Vec::new() },
        Message::Vectors { id: 1, width: 4, values: floats(&mut seeded, 100_000)? },
        Message::Scores { id: u64::MAX, values: vec![f32::MIN, f32::MAX, 0.0, -0.0, f32::INFINITY] },
        Message::Failed { id: 0, reason: String::new() },
        Message::Hello { version: 0, token: String::new(), allowance: None },
        Message::Ready(Model {
            timing: Timing { shapes: vec![TimingShape { rows: 4, tokens: 8, micros: 2_000 }; 64] },
            ..model(&mut seeded)?
        }),
        asked("note.log", Sent::Bytes(vec![0, 1, 2, 255])),
        asked("deck.pptx", Sent::Path { path: "files/deck.pptx".to_owned(), size: u64::MAX }),
        asked("", Sent::Path { path: String::new(), size: 0 }),
        Message::Reading { id: u64::MAX, path: String::new(), place: InnerPlace::default() },
        Message::Readouts {
            id: u64::MAX,
            readouts: Readout::whole(vec![
                Piece {
                    kind: Kind::Heading(2),
                    text: "A heading".to_owned(),
                    place: Some(Place::Page(12)),
                    marked: true,
                },
                Piece { kind: Kind::Paragraph, text: String::new(), place: None, marked: false },
                Piece {
                    kind: Kind::Paragraph,
                    text: "sheet".to_owned(),
                    place: Some(Place::Sheet { name: "Sales".to_owned(), first: 4, last: 9 }),
                    marked: false,
                },
            ]),
        },
    ];
    for message in cases {
        assert_eq!(Message::decode(&message.encode())?, message);
    }
    Ok(())
}

#[test]
fn an_unknown_kind_or_no_bytes_are_rejected() {
    assert_eq!(Message::decode(&[]), Err(Damaged));
    for kind in [0_u8, 9, 10, 16, 100, 255] {
        assert_eq!(Message::decode(&[kind]), Err(Damaged), "kind {kind}");
    }
}

#[test]
fn trailing_bytes_are_rejected_for_every_kind() -> Tested {
    for message in every_kind()? {
        let mut bytes = message.encode();
        bytes.push(0);
        assert_eq!(Message::decode(&bytes), Err(Damaged), "{message:?}");
    }
    Ok(())
}

#[test]
fn truncated_bytes_are_rejected_at_every_cut() -> Tested {
    for message in every_kind()? {
        let bytes = message.encode();
        for cut in 0..bytes.len() {
            let decoded = Message::decode(bytes.get(..cut).unwrap_or_default());
            let old = match (&message, &decoded) {
                (Message::Ready(full), Ok(Message::Ready(_))) if !full.timing.shapes.is_empty() => {
                    Some(Model { timing: Timing::default(), ..full.clone() })
                }
                _ => None,
            };
            if let Some(old) = old {
                assert_eq!(decoded, Ok(Message::Ready(old)), "{message:?} cut at {cut}");
            } else {
                assert_eq!(decoded, Err(Damaged), "{message:?} cut at {cut}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_row_count_beyond_the_bound_is_refused() {
    let too_many = MOST_ROWS + 1;
    let mut writer = Writer::default();
    writer.byte(3);
    writer.number(0);
    writer.byte(0);
    writer.number(0);
    writer.number(too_many);
    for _ in 0..too_many {
        writer.byte(0);
    }
    assert_eq!(Message::decode(&writer.finish()), Err(Damaged));
}

#[test]
fn announced_counts_beyond_the_bytes_are_rejected_without_exhausting_memory() {
    let forever = [0xff_u8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
    for kind in [3_u8, 5] {
        let mut bytes = vec![kind, 0, 0, 0, 0];
        bytes.extend_from_slice(&forever);
        assert_eq!(Message::decode(&bytes), Err(Damaged), "rows of kind {kind}");
    }
    for count in [forever.as_slice(), [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01].as_slice()] {
        let mut vectors = vec![4_u8, 0, 1];
        vectors.extend_from_slice(count);
        assert_eq!(Message::decode(&vectors), Err(Damaged));
        let mut scores = vec![6_u8, 0];
        scores.extend_from_slice(count);
        assert_eq!(Message::decode(&scores), Err(Damaged));
    }
}

#[test]
fn a_number_too_long_or_a_value_out_of_range_is_rejected() {
    let overlong = [vec![1_u8], vec![0x80; 11]].concat();
    assert_eq!(Message::decode(&overlong), Err(Damaged));
    let beyond = [1_u8, 0x80, 0x80, 0x80, 0x80, 0x10, 0];
    assert_eq!(Message::decode(&beyond), Err(Damaged), "a version above u32");
}

#[test]
fn text_that_is_not_utf8_is_rejected() {
    assert_eq!(Message::decode(&[7, 0, 2, 0xc3, 0x28]), Err(Damaged));
    assert_eq!(Message::decode(&[7, 5, 0]).ok(), Some(Message::Failed { id: 5, reason: String::new() }));
}

const fn piece(text: String, place: Option<Place>) -> Piece {
    Piece { kind: Kind::Paragraph, text, place, marked: false }
}

#[test]
fn rows_blocks_and_their_bytes_of_exactly_the_bound_are_read_and_one_more_is_refused() -> Tested {
    let call = Ticket { id: 1, urgent: false, budget_ms: 0 };
    let (rows, blocks, bytes) =
        (usize::try_from(MOST_ROWS)?, usize::try_from(MOST_BLOCKS)?, usize::try_from(MOST_BLOCK_BYTES)?);
    let whole = [
        Message::Encode { call, rows: vec![Vec::new(); rows] },
        Message::Readouts { id: 1, readouts: Readout::whole(vec![piece(String::new(), None); blocks]) },
        Message::Readouts { id: 1, readouts: Readout::whole(vec![piece("x".repeat(bytes), None)]) },
        Message::Readouts {
            id: 1,
            readouts: Readout::whole(vec![piece(String::new(), Some(sheet("x".repeat(bytes))))]),
        },
    ];
    for message in whole {
        assert_eq!(Message::decode(&message.encode()).as_ref(), Ok(&message));
    }
    let beyond = [
        Message::Encode { call, rows: vec![Vec::new(); rows + 1] },
        Message::Readouts { id: 1, readouts: Readout::whole(vec![piece(String::new(), None); blocks + 1]) },
        Message::Readouts { id: 1, readouts: Readout::whole(vec![piece("x".repeat(bytes + 1), None)]) },
        Message::Readouts {
            id: 1,
            readouts: Readout::whole(vec![piece(String::new(), Some(sheet("x".repeat(bytes + 1))))]),
        },
    ];
    for message in beyond {
        assert_eq!(Message::decode(&message.encode()), Err(Damaged));
    }
    Ok(())
}

#[test]
fn a_block_flag_that_is_neither_set_nor_clear_is_refused() -> Tested {
    let described = model(&mut Seeded::new(9))?;
    let asked = |urgent| Message::Encode { call: Ticket { id: 7, urgent, budget_ms: 0 }, rows: vec![vec![1, 2]] };
    let ready = |work| Message::Ready(Model { work, ..described.clone() });
    for (clear, set) in [(asked(false), asked(true)), (ready(ModelWork::Embeds), ready(ModelWork::Ranks))] {
        let (clear_bytes, set_bytes) = (clear.encode(), set.encode());
        let place = clear_bytes
            .iter()
            .zip(&set_bytes)
            .position(|(one, other)| one != other)
            .ok_or("the flag changes no byte")?;
        let mut odd = clear_bytes.clone();
        *odd.get_mut(place).ok_or("the flag's byte is missing")? = 3;
        assert_eq!(Message::decode(&clear_bytes), Ok(clear));
        assert_eq!(Message::decode(&set_bytes), Ok(set));
        assert_eq!(Message::decode(&odd), Err(Damaged), "a flag byte of 3 at {place}");
    }
    let mut writer = crate::blocks::readouts_up_to_blocks();
    writer.number(1);
    writer.byte(Kind::Paragraph.tag());
    writer.text("ok");
    writer.byte(0);
    writer.byte(2);
    assert_eq!(Message::decode(&writer.finish()), Err(Damaged), "a block mark byte of 2");
    Ok(())
}
