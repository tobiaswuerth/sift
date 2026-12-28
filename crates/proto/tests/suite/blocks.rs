use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::wire::{Damaged, Writer};
use sift_proto::block::{MOST_BLOCK_BYTES, MOST_BLOCKS, Piece, fits};
use sift_proto::converting::Message;
use sift_proto::readout::Readout;
use sift_proto::wired::Wired;

const fn piece(text: String, place: Option<Place>) -> Piece {
    Piece { kind: Kind::Paragraph, text, place, marked: false }
}

fn huge_sheet() -> Place {
    let name = "x".repeat(usize::try_from(MOST_BLOCK_BYTES).unwrap_or(0).saturating_add(1));
    Place::Sheet { name, first: 1, last: 1 }
}

pub(crate) fn readouts_up_to_blocks() -> Writer {
    let mut writer = Writer::default();
    writer.byte(10);
    writer.number(0);
    writer.number(1);
    writer.text("");
    writer.number(0);
    writer.byte(0);
    writer
}

#[test]
fn a_framed_readout_without_blocks_is_read() {
    let mut writer = readouts_up_to_blocks();
    writer.number(0);
    writer.byte(0);
    writer.number(0);
    assert_eq!(
        Message::decode(&writer.finish()),
        Ok(Message::Readouts { id: 0, readouts: Readout::whole(Vec::new()) })
    );
}

#[test]
fn a_block_count_beyond_the_bound_is_refused() {
    let mut writer = readouts_up_to_blocks();
    writer.number(MOST_BLOCKS + 1);
    assert_eq!(Message::decode(&writer.finish()), Err(Damaged));
}

#[test]
fn a_block_length_beyond_the_bound_is_refused() {
    let of = |length: u64| {
        let text = "x".repeat(usize::try_from(length).unwrap_or(0));
        Message::Readouts { id: 1, readouts: Readout::whole(vec![piece(text, None)]) }
    };
    assert_eq!(Message::decode(&of(MOST_BLOCK_BYTES).encode()), Ok(of(MOST_BLOCK_BYTES)));
    assert_eq!(Message::decode(&of(MOST_BLOCK_BYTES + 1).encode()), Err(Damaged));
}

#[test]
fn a_sheet_name_beyond_the_bound_is_refused() {
    let blocks =
        Message::Readouts { id: 1, readouts: Readout::whole(vec![piece("ok".to_owned(), Some(huge_sheet()))]) };
    assert_eq!(Message::decode(&blocks.encode()), Err(Damaged));
}

#[test]
fn an_unknown_block_kind_is_refused() {
    let mut writer = readouts_up_to_blocks();
    writer.number(1);
    writer.byte(250);
    writer.text("text");
    writer.byte(0);
    writer.byte(0);
    writer.byte(0);
    writer.number(0);
    assert_eq!(Message::decode(&writer.finish()), Err(Damaged));
}

#[test]
fn too_many_blocks_do_not_fit() {
    let count = usize::try_from(MOST_BLOCKS).unwrap_or(0);
    assert!(fits(&vec![piece("ok".to_owned(), None); count]));
    assert!(!fits(&vec![piece("ok".to_owned(), None); count + 1]));
}

#[test]
fn a_text_or_sheet_name_beyond_the_bound_does_not_fit() {
    let bytes = usize::try_from(MOST_BLOCK_BYTES).unwrap_or(0);
    assert!(fits(&[piece("x".repeat(bytes), None)]));
    assert!(!fits(&[piece("x".repeat(bytes + 1), None)]));
    assert!(!fits(&[piece("ok".to_owned(), Some(huge_sheet()))]));
    assert!(fits(&[piece("ok".to_owned(), Some(Place::Slide(3)))]));
}
