use sift_model::protobuf::Emitter;
use sift_testkit::seeded::Seeded;

use crate::reader::{Content, Tested, fields, varint};

const DRAWS: u32 = 500;
const WIDTHS: u64 = 64;
const SEED: u64 = 11;

fn varint_bytes(value: u64) -> Vec<u8> {
    let mut writer = Emitter::default();
    writer.varint(value);
    writer.finish()
}

#[test]
fn a_varint_takes_seven_bits_a_byte_at_the_edges_of_its_range() {
    assert_eq!(varint_bytes(0), [0x00]);
    assert_eq!(varint_bytes(127), [0x7f]);
    assert_eq!(varint_bytes(128), [0x80, 0x01]);
    assert_eq!(varint_bytes(300), [0xac, 0x02]);
    assert_eq!(varint_bytes(u64::MAX), [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
}

#[test]
fn drawn_varints_of_every_width_read_back_as_written() -> Tested {
    let mut seeded = Seeded::new(SEED);
    for _ in 0..DRAWS {
        let width = seeded.below(WIDTHS);
        let value = seeded.draw().checked_shr(u32::try_from(width)?).unwrap_or(0);
        let bytes = varint_bytes(value);
        let mut rest = bytes.as_slice();
        assert_eq!(varint(&mut rest)?, value);
        assert_eq!(rest, <&[u8]>::default());
    }
    Ok(())
}

#[test]
fn an_unsigned_field_is_its_key_and_its_varint() {
    let mut writer = Emitter::default();
    writer.natural(1, 150);
    assert_eq!(writer.finish(), [0x08, 0x96, 0x01]);
}

#[test]
fn a_field_number_beyond_fifteen_takes_two_key_bytes() {
    let mut writer = Emitter::default();
    writer.natural(16, 1);
    assert_eq!(writer.finish(), [0x80, 0x01, 0x01]);
}

#[test]
fn a_negative_integer_takes_ten_bytes_after_its_key() {
    let mut writer = Emitter::default();
    writer.integer(1, -1);
    assert_eq!(writer.finish(), [0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
}

#[test]
fn a_text_field_is_its_key_its_length_and_its_bytes() {
    let mut writer = Emitter::default();
    writer.text(2, "testing");
    assert_eq!(writer.finish(), [0x12, 0x07, b't', b'e', b's', b't', b'i', b'n', b'g']);
}

#[test]
fn an_empty_text_field_is_still_written() {
    let mut writer = Emitter::default();
    writer.text(1, "");
    assert_eq!(writer.finish(), [0x0a, 0x00]);
}

#[test]
fn a_float_field_is_four_little_endian_bytes() {
    let mut writer = Emitter::default();
    writer.float(1, 1.0);
    assert_eq!(writer.finish(), [0x0d, 0x00, 0x00, 0x80, 0x3f]);
}

#[test]
fn a_bytes_field_longer_than_127_bytes_has_a_two_byte_length() -> Tested {
    let payload = vec![7_u8; 200];
    let mut writer = Emitter::default();
    writer.bytes(9, &payload);
    let bytes = writer.finish();
    assert_eq!(bytes.get(..3), Some([0x4a, 0xc8, 0x01].as_slice()));
    assert_eq!(fields(&bytes)?.first().map(|field| field.content.clone()), Some(Content::Bytes(payload)));
    Ok(())
}

#[test]
fn a_nested_message_is_written_as_a_length_delimited_field() {
    let mut inner = Emitter::default();
    inner.natural(1, 150);
    let mut outer = Emitter::default();
    outer.message(3, &inner);
    assert_eq!(outer.finish(), [0x1a, 0x03, 0x08, 0x96, 0x01]);
}
