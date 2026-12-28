use std::fmt::Write as _;
use std::path::Path;

use sift_core::page::{PageToRead, PageView, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::{MOST_BLOCK_BYTES, MOST_BLOCKS, Piece};
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::ending::STUCK_EXIT;
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::{MOST_RAW, MOST_READ_FIELDS, MOST_READ_NAME, MOST_READOUTS, Readout};
use sift_proto::wired::Wired;
use sift_testkit::golden::assert_golden;

use crate::readout::every_body;

type Named = (&'static str, Message);

const CALL: Ticket = Ticket { id: 300, urgent: true, budget_ms: 1500 };

fn answered() -> Vec<Named> {
    vec![
        ("failed", Message::Failed { id: 6, reason: "no".to_owned() }),
        ("refused", Message::Refused { id: 7, reason: "no".to_owned() }),
        ("bye", Message::Bye),
    ]
}

fn every_kind() -> Readout {
    let sheet = Place::Sheet { name: "sum".to_owned(), first: 2, last: 9 };
    let places = [Some(Place::Page(1)), Some(Place::Slide(4)), Some(sheet), None];
    let kinds = [Kind::Paragraph, Kind::Code, Kind::Item, Kind::Table];
    let blocks =
        kinds.into_iter().zip(places).map(|(kind, place)| Piece { kind, text: "a".to_owned(), place, marked: false });
    let causes = [ReadingCause::Wordless, ReadingCause::Unseen, ReadingCause::Garbled, ReadingCause::Pictured];
    let to_read = (1..).zip(causes).map(|(number, cause)| PageToRead::whole(number, cause)).collect();
    Readout { to_read, ..Readout::of(blocks.collect()) }
}

fn converted() -> Vec<Named> {
    let place = InnerPlace::default().inner(3).inner(1);
    let terms = ReadTerms { after: place.clone(), unread: vec!["pdf".to_owned()] };
    let name = || "pack.zip".to_owned();
    let path = Sent::Path { path: "kit/pack.zip".to_owned(), size: 300 };
    let whole = || ReadTerms::default();
    let wanted = PagesWanted { within: "quay.pdf".to_owned(), pages: vec![PageView::whole(2)], longest: 1540 };
    let page = DrawnPage { number: 2, part: 3, width: 1, height: 2, pixels: vec![1, 2, 3, 4, 5, 6] };
    let first = every_body().into_iter().next().into_iter();
    let parts = first.map(|readout| ("part", Message::Part { id: 10, place: place.clone(), readout }));
    let mut messages = vec![
        ("convert", Message::Convert { call: CALL, name: name(), sent: Sent::Bytes(vec![9, 8]), terms }),
        ("convert at a path", Message::Convert { call: CALL, name: name(), sent: path, terms: whole() }),
        ("reading", Message::Reading { id: 9, path: "a.md".to_owned(), place: place.clone() }),
        ("readouts", Message::Readouts { id: 11, readouts: every_body() }),
        ("readouts of every kind", Message::Readouts { id: 11, readouts: vec![every_kind()] }),
        ("draw", Message::Draw { call: CALL, name: name(), sent: Sent::Bytes(vec![9]), wanted }),
        ("drawn", Message::Drawn { id: 12, page }),
        ("undrawn", Message::Undrawn { id: 13, number: 2, part: 3, reason: "no".to_owned() }),
    ];
    messages.extend(parts);
    messages
}

pub(crate) fn every() -> Vec<Named> {
    [answered(), converted()].concat()
}

pub(crate) fn assert_keeps_bytes<M: Wired + PartialEq + std::fmt::Debug>(
    named: &[(&str, M)],
    golden: &str,
) -> Result<(), std::fmt::Error> {
    let mut told = String::new();
    for (name, message) in named {
        let bytes = message.encode();
        assert_eq!(M::decode(&bytes).as_ref(), Ok(message), "{name}");
        write!(told, "{name}:")?;
        bytes.iter().try_for_each(|byte| write!(told, " {byte:02x}"))?;
        writeln!(told)?;
    }
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), golden, &told);
    Ok(())
}

#[test]
fn each_message_keeps_its_bytes_and_is_read_from_them() -> Result<(), std::fmt::Error> {
    assert_keeps_bytes(&every(), "frames.txt")
}

#[test]
fn the_bounds_and_the_ends_that_two_programs_share_keep_their_values() {
    assert_eq!((MOST_BLOCKS, MOST_BLOCK_BYTES), (1_048_576, 1_048_576));
    assert_eq!([MOST_READOUTS, MOST_READ_FIELDS, MOST_READ_NAME, MOST_RAW], [4_096, 256, 1_024, 67_108_864]);
    assert_eq!(STUCK_EXIT, 70);
}
