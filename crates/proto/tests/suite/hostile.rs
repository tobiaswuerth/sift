use std::io::ErrorKind;

use sift_core::hash::checksum;
use sift_core::wire::{Damaged, Writer};
use sift_proto::message::Message;
use sift_proto::stream::{MOST_MESSAGE, receive, send};
use sift_testkit::seeded::Seeded;

use crate::frames::every;

const ROUNDS: u64 = 3000;
const SHORT: u64 = 40;
const FORCED_TAGS: u8 = 8;
const WIDE_COUNT: [u8; 10] = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];

#[derive(Debug, PartialEq, Eq)]
enum Settled {
    Read,
    Ended,
    Refused(ErrorKind),
}

fn settle(wire: &[u8]) -> Settled {
    let mut from = wire;
    match receive(&mut from) {
        Ok(Some(_)) => Settled::Read,
        Ok(None) => Settled::Ended,
        Err(error) => Settled::Refused(error.kind()),
    }
}

fn header(length: u64, sum: u64) -> Vec<u8> {
    [length.to_le_bytes(), sum.to_le_bytes()].concat()
}

fn framed(body: &[u8]) -> Vec<u8> {
    [header(u64::try_from(body.len()).unwrap_or(u64::MAX), checksum(body)), body.to_vec()].concat()
}

fn small(seeded: &mut Seeded) -> usize {
    usize::try_from(seeded.below(SHORT)).unwrap_or(0)
}

fn noise(seeded: &mut Seeded) -> Vec<u8> {
    let count = small(seeded);
    seeded.bytes(count)
}

fn sent(message: &Message) -> Vec<u8> {
    let mut wire = Vec::new();
    send(&mut wire, message).map_or_else(|_| Vec::new(), |()| wire)
}

fn valid(seeded: &mut Seeded) -> Message {
    let count = seeded.below(4);
    let words = seeded.words(count);
    match seeded.below(3) {
        0 => Message::Bye,
        1 => Message::Failed { id: seeded.draw(), reason: words },
        _ => Message::Hello { version: 1, token: words, allowance: None },
    }
}

fn hostile_body(seeded: &mut Seeded) -> Vec<u8> {
    let tail = noise(seeded);
    let unknown = u8::try_from(seeded.below(247)).unwrap_or(0).saturating_add(9);
    match seeded.below(7) {
        0 => Vec::new(),
        1 => [vec![unknown], tail].concat(),
        2 => vec![0],
        3 => vec![7, 0, 2, 0xc3, 0x28],
        4 => [vec![3, 0, 0, 0, 0], WIDE_COUNT.to_vec()].concat(),
        5 => [vec![4, 0, 1], WIDE_COUNT.to_vec()].concat(),
        _ => vec![1, 0x80],
    }
}

fn case(seeded: &mut Seeded) -> (Vec<u8>, Settled) {
    match seeded.below(7) {
        0 => {
            let announced = seeded.below(SHORT);
            let present = noise(seeded);
            let wire = [header(announced, seeded.draw()), present.clone()].concat();
            let kind = if u64::try_from(present.len()).unwrap_or(0) < announced {
                ErrorKind::UnexpectedEof
            } else {
                ErrorKind::InvalidData
            };
            (wire, Settled::Refused(kind))
        }
        1 => {
            let length =
                MOST_MESSAGE.saturating_add(1).saturating_add(seeded.below(u64::MAX.saturating_sub(MOST_MESSAGE)));
            ([header(length, seeded.draw()), noise(seeded)].concat(), Settled::Refused(ErrorKind::InvalidData))
        }
        2 => {
            let wire = sent(&valid(seeded));
            let cut = small(seeded).min(wire.len().saturating_sub(1));
            let settled = if cut == 0 { Settled::Ended } else { Settled::Refused(ErrorKind::UnexpectedEof) };
            (wire.get(..cut).unwrap_or_default().to_vec(), settled)
        }
        3 => (framed(&hostile_body(seeded)), Settled::Refused(ErrorKind::InvalidData)),
        4 => (sent(&valid(seeded)), Settled::Read),
        5 => {
            let mut wire = sent(&valid(seeded));
            let beyond = u64::try_from(wire.len().saturating_sub(8)).unwrap_or(1);
            let place = usize::try_from(seeded.below(beyond)).unwrap_or(0).saturating_add(8);
            let bit = u8::try_from(seeded.below(8)).unwrap_or(0);
            if let Some(byte) = wire.get_mut(place) {
                *byte ^= 1 << bit;
            }
            (wire, Settled::Refused(ErrorKind::InvalidData))
        }
        _ => {
            let (tag, rest) =
                (u8::try_from(seeded.below(u64::from(FORCED_TAGS))).unwrap_or(0).saturating_add(1), noise(seeded));
            let body = [vec![tag], rest].concat();
            let wire = framed(&body);
            let settled = match Message::decode(&body) {
                Ok(_) => Settled::Read,
                Err(_) => Settled::Refused(ErrorKind::InvalidData),
            };
            (wire, settled)
        }
    }
}

#[test]
fn hostile_frames_are_refused() {
    let mut seeded = Seeded::new(2024);
    for round in 0..ROUNDS {
        let (wire, expected) = case(&mut seeded);
        assert_eq!(settle(&wire), expected, "round {round}: {wire:?}");
    }
}

fn chosen(seeded: &mut Seeded, count: usize) -> usize {
    usize::try_from(seeded.below(u64::try_from(count).unwrap_or(1))).unwrap_or(0)
}

fn altered(seeded: &mut Seeded, mut body: Vec<u8>) -> Vec<u8> {
    let place = chosen(seeded, body.len());
    if let Some(byte) = body.get_mut(place) {
        *byte ^= 1_u8.checked_shl(u32::try_from(seeded.below(8)).unwrap_or(0)).unwrap_or(0);
    }
    body
}

#[test]
fn hostile_bodies_are_read_or_refused_and_what_is_read_encodes_stably() -> Result<(), Damaged> {
    let mut seeded = Seeded::new(31);
    let (sent, mut read) = (every()?, 0_u64);
    for round in 0..ROUNDS {
        let tag = u8::try_from(seeded.below(18)).unwrap_or(0);
        let noisy = [vec![tag], noise(&mut seeded)].concat();
        let whole = sent.get(chosen(&mut seeded, sent.len())).map_or_default(|(_, message)| message.encode());
        let altered = altered(&mut seeded, whole);
        for body in [noisy, altered] {
            let first = Message::decode(&body);
            let again = first.clone().and_then(|message| Message::decode(&message.encode()));
            assert_eq!(again.map(|message| message.encode()), first.clone().map(|message| message.encode()), "{round}");
            read += u64::from(first.is_ok());
        }
    }
    assert!((ROUNDS / 10..ROUNDS).contains(&read), "{read} were read");
    Ok(())
}

fn ready_body(seeded: &mut Seeded, shapes: Option<u64>) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.byte(2);
    writer.raw(&seeded.bytes(32));
    writer.raw(&seeded.bytes(32));
    for _ in 0..3 {
        writer.number(seeded.below(u64::from(u32::MAX)));
    }
    let work = u8::try_from(seeded.below(3)).unwrap_or(0);
    writer.byte(work);
    if work == 2 {
        writer.number(seeded.below(70));
        writer.number(seeded.below(3000));
    }
    let device_count = seeded.below(4);
    let device = seeded.words(device_count);
    writer.text(&device);
    if let Some(count) = shapes {
        writer.number(count);
        for _ in 0..count {
            writer.number(seeded.below(100).saturating_add(1));
            writer.number(seeded.below(100).saturating_add(1));
            writer.number(seeded.below(1_000_000).saturating_add(1));
        }
    }
    writer.finish()
}

#[test]
fn ready_greetings_with_and_without_a_timing_table_are_read_or_refused() {
    let mut seeded = Seeded::new(19);
    let mut read = 0_u64;
    for round in 0..ROUNDS {
        let count = seeded.below(5);
        let timed = seeded.below(2) == 1;
        let mut body = ready_body(&mut seeded, timed.then_some(count));
        match seeded.below(4) {
            0 => body.truncate(usize::try_from(seeded.below(u64::try_from(body.len()).unwrap_or(0))).unwrap_or(0)),
            1 => {
                let extra = usize::try_from(seeded.below(8)).unwrap_or(0);
                body.extend(seeded.bytes(extra));
            }
            2 => {
                let place = usize::try_from(seeded.below(u64::try_from(body.len().saturating_add(1)).unwrap_or(1)))
                    .unwrap_or(0);
                if let Some(byte) = body.get_mut(place) {
                    *byte ^= 1_u8.checked_shl(u32::try_from(seeded.below(8)).unwrap_or(0)).unwrap_or(0);
                }
            }
            _ => {}
        }
        let first = Message::decode(&body);
        let again = first.clone().ok().and_then(|message| Message::decode(&message.encode()).ok());
        assert_eq!(again, first.as_ref().ok().cloned(), "round {round}");
        read += u64::from(first.is_ok());
    }
    assert!((ROUNDS / 10..ROUNDS).contains(&read), "{read} were read");
}

#[test]
fn a_frame_announcing_exactly_the_limit_is_read_for_its_body_not_refused_for_size() {
    let wire = header(MOST_MESSAGE, 0);
    assert_eq!(settle(&wire), Settled::Refused(ErrorKind::UnexpectedEof));
}
