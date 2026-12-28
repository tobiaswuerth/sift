use sift_core::page::PageView;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::wire::Damaged;
use sift_proto::block::Piece;
use sift_proto::block::{MOST_BLOCK_BYTES, MOST_BLOCKS};
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::Readout;
use sift_proto::wired::Wired;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn call(seeded: &mut Seeded) -> Result<Ticket, std::num::TryFromIntError> {
    Ok(Ticket { id: seeded.draw(), urgent: seeded.below(2) == 1, budget_ms: u32::try_from(seeded.below(1 << 32))? })
}

fn text(seeded: &mut Seeded) -> String {
    let count = seeded.below(5);
    let words = seeded.words(count);
    if seeded.below(2) == 0 { words } else { format!("{words} \u{fc}ber \u{4e2d}\u{6587} \u{1f600}") }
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
    Ok(match seeded.below(10) {
        0 => Message::Failed { id: seeded.draw(), reason: text(seeded) },
        1 => Message::Convert {
            call: call(seeded)?,
            name: text(seeded),
            sent: Sent::Bytes(seeded.bytes(8)),
            terms: ReadTerms { after: InnerPlace::default().inner(3), unread: vec![text(seeded)] },
        },
        2 => Message::Readouts { id: seeded.draw(), readouts: Readout::whole(blocks(seeded)) },
        3 => Message::Refused { id: seeded.draw(), reason: text(seeded) },
        4 => Message::Draw {
            call: call(seeded)?,
            name: text(seeded),
            sent: Sent::Bytes(seeded.bytes(8)),
            wanted: PagesWanted {
                within: text(seeded),
                pages: [1, 4, 300].map(PageView::whole).to_vec(),
                longest: 1540,
            },
        },
        5 => Message::Drawn {
            id: seeded.draw(),
            page: DrawnPage { number: 4, part: 0, width: 2, height: 3, pixels: seeded.bytes(18) },
        },
        6 => Message::Undrawn { id: seeded.draw(), number: 300, part: 0, reason: text(seeded) },
        7 => Message::Reading { id: seeded.draw(), path: text(seeded), place: InnerPlace::default().inner(2) },
        8 => Message::Part {
            id: seeded.draw(),
            place: InnerPlace::default().inner(1).inner(0),
            readout: Readout::of(blocks(seeded)),
        },
        _ => Message::Bye,
    })
}

fn every_kind() -> Result<Vec<Message>, std::num::TryFromIntError> {
    let mut seeded = Seeded::new(5);
    let mut found = Vec::new();
    while found.len() < 10 {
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
fn empty_and_extreme_payloads_survive() -> Tested {
    let call = Ticket { id: u64::MAX, urgent: true, budget_ms: u32::MAX };
    let asked = |name: &str, sent| Message::Convert { call, name: name.to_owned(), sent, terms: ReadTerms::default() };
    let cases = [
        Message::Failed { id: 0, reason: String::new() },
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
    for kind in [0_u8, 1, 2, 3, 4, 5, 6, 17, 100, 255] {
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
            assert_eq!(decoded, Err(Damaged), "{message:?} cut at {cut}");
        }
    }
    Ok(())
}

#[test]
fn a_number_too_long_or_a_value_out_of_range_is_rejected() {
    let overlong = [vec![7_u8], vec![0x80; 11]].concat();
    assert_eq!(Message::decode(&overlong), Err(Damaged));
    let beyond = [14_u8, 1, 0x80, 0x80, 0x80, 0x80, 0x10, 0, 0];
    assert_eq!(Message::decode(&beyond), Err(Damaged), "a page number above u32");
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
fn blocks_and_their_bytes_of_exactly_the_bound_are_read_and_one_more_is_refused() -> Tested {
    let (blocks, bytes) = (usize::try_from(MOST_BLOCKS)?, usize::try_from(MOST_BLOCK_BYTES)?);
    let whole = [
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
fn a_flag_that_is_neither_set_nor_clear_is_refused() -> Tested {
    let asked = |urgent| Message::Convert {
        call: Ticket { id: 7, urgent, budget_ms: 0 },
        name: "a".to_owned(),
        sent: Sent::Bytes(Vec::new()),
        terms: ReadTerms::default(),
    };
    let (clear_bytes, set_bytes) = (asked(false).encode(), asked(true).encode());
    let place =
        clear_bytes.iter().zip(&set_bytes).position(|(one, other)| one != other).ok_or("the flag changes no byte")?;
    let mut odd = clear_bytes.clone();
    *odd.get_mut(place).ok_or("the flag's byte is missing")? = 3;
    assert_eq!(Message::decode(&clear_bytes), Ok(asked(false)));
    assert_eq!(Message::decode(&set_bytes), Ok(asked(true)));
    assert_eq!(Message::decode(&odd), Err(Damaged), "a flag byte of 3 at {place}");
    let mut writer = crate::blocks::readouts_up_to_blocks();
    writer.number(1);
    writer.byte(Kind::Paragraph.tag());
    writer.text("ok");
    writer.byte(0);
    writer.byte(2);
    assert_eq!(Message::decode(&writer.finish()), Err(Damaged), "a block mark byte of 2");
    Ok(())
}
