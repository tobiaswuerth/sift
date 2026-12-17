use sift_core::hash::ContentHash;
use sift_proto::message::{Call, Message, Model};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn floats(seeded: &mut Seeded, count: u64) -> Result<Vec<f32>, std::num::TryFromIntError> {
    (0..count).map(|_| Ok(f32::from(u16::try_from(seeded.below(60_000))?) / 7.0 - 4000.0)).collect()
}

fn rows(seeded: &mut Seeded, count: u64, longest: u64) -> Result<Vec<Vec<u32>>, std::num::TryFromIntError> {
    (0..count)
        .map(|_| {
            let length = seeded.below(longest + 1);
            (0..length).map(|_| u32::try_from(seeded.below(u64::from(u32::MAX) + 1))).collect()
        })
        .collect()
}

fn call(seeded: &mut Seeded) -> Result<Call, std::num::TryFromIntError> {
    Ok(Call { id: seeded.draw(), urgent: seeded.below(2) == 1, budget_ms: u32::try_from(seeded.below(1 << 32))? })
}

fn text(seeded: &mut Seeded) -> String {
    let count = seeded.below(5);
    let words = seeded.words(count);
    if seeded.below(2) == 0 { words } else { format!("{words} \u{fc}ber \u{4e2d}\u{6587} \u{1f600}") }
}

fn model(seeded: &mut Seeded) -> Result<Model, std::num::TryFromIntError> {
    Ok(Model {
        front: ContentHash::of(&seeded.bytes(8)),
        weights: ContentHash::of(&seeded.bytes(8)),
        width: u32::try_from(seeded.below(5000))?,
        most_tokens: u32::try_from(seeded.below(9000))?,
        ranks: seeded.below(2) == 1,
        device: text(seeded),
    })
}

fn drawn(seeded: &mut Seeded) -> Result<Message, std::num::TryFromIntError> {
    Ok(match seeded.below(8) {
        0 => Message::Hello { version: u32::try_from(seeded.below(1 << 32))?, token: text(seeded) },
        1 => Message::Ready(model(seeded)?),
        2 => Message::Encode { call: call(seeded)?, rows: rows(seeded, 6, 20)? },
        3 => Message::Vectors { id: seeded.draw(), width: 3, values: floats(seeded, 12)? },
        4 => Message::Rank { call: call(seeded)?, pairs: rows(seeded, 4, 20)? },
        5 => Message::Scores { id: seeded.draw(), values: floats(seeded, 5)? },
        6 => Message::Failed { id: seeded.draw(), reason: text(seeded) },
        _ => Message::Bye,
    })
}

fn every_kind() -> Result<Vec<Message>, std::num::TryFromIntError> {
    let mut seeded = Seeded::new(5);
    let mut found = Vec::new();
    while found.len() < 8 {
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
    let call = Call { id: u64::MAX, urgent: true, budget_ms: u32::MAX };
    let mut seeded = Seeded::new(3);
    let large = rows(&mut seeded, 40, 5000)?;
    let cases = [
        Message::Encode { call, rows: Vec::new() },
        Message::Encode { call, rows: vec![Vec::new(), vec![u32::MAX, 0], Vec::new()] },
        Message::Rank { call: Call { urgent: false, ..call }, pairs: large },
        Message::Vectors { id: 0, width: u32::MAX, values: Vec::new() },
        Message::Vectors { id: 1, width: 4, values: floats(&mut seeded, 100_000)? },
        Message::Scores { id: u64::MAX, values: vec![f32::MIN, f32::MAX, 0.0, -0.0, f32::INFINITY] },
        Message::Failed { id: 0, reason: String::new() },
        Message::Hello { version: 0, token: String::new() },
    ];
    for message in cases {
        assert_eq!(Message::decode(&message.encode())?, message);
    }
    Ok(())
}

#[test]
fn an_unknown_kind_or_no_bytes_are_rejected() {
    assert!(Message::decode(&[]).is_err());
    for kind in [0_u8, 9, 10, 100, 255] {
        assert!(Message::decode(&[kind]).is_err(), "kind {kind}");
    }
}

#[test]
fn trailing_bytes_are_rejected_for_every_kind() -> Tested {
    for message in every_kind()? {
        let mut bytes = message.encode();
        bytes.push(0);
        assert!(Message::decode(&bytes).is_err(), "{message:?}");
    }
    Ok(())
}

#[test]
fn truncated_bytes_are_rejected_at_every_cut() -> Tested {
    for message in every_kind()? {
        let bytes = message.encode();
        for cut in 0..bytes.len() {
            assert!(Message::decode(bytes.get(..cut).unwrap_or_default()).is_err(), "{message:?} cut at {cut}");
        }
    }
    Ok(())
}

#[test]
fn announced_counts_beyond_the_bytes_are_rejected_without_exhausting_memory() {
    let forever = [0xff_u8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
    for kind in [3_u8, 5] {
        let mut bytes = vec![kind, 0, 0, 0, 0];
        bytes.extend_from_slice(&forever);
        assert!(Message::decode(&bytes).is_err(), "rows of kind {kind}");
    }
    for count in [forever.as_slice(), [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01].as_slice()] {
        let mut vectors = vec![4_u8, 0, 1];
        vectors.extend_from_slice(count);
        assert!(Message::decode(&vectors).is_err());
        let mut scores = vec![6_u8, 0];
        scores.extend_from_slice(count);
        assert!(Message::decode(&scores).is_err());
    }
}

#[test]
fn a_number_too_long_or_a_value_out_of_range_is_rejected() {
    let overlong = [vec![1_u8], vec![0x80; 11]].concat();
    assert!(Message::decode(&overlong).is_err());
    let beyond = [1_u8, 0x80, 0x80, 0x80, 0x80, 0x10, 0];
    assert!(Message::decode(&beyond).is_err(), "a version above u32");
}

#[test]
fn text_that_is_not_utf8_is_rejected() {
    assert!(Message::decode(&[7, 0, 2, 0xc3, 0x28]).is_err());
    assert_eq!(Message::decode(&[7, 5, 0]).ok(), Some(Message::Failed { id: 5, reason: String::new() }));
}

#[test]
fn a_flag_that_is_neither_set_nor_clear_is_refused() -> Tested {
    let described = model(&mut Seeded::new(9))?;
    let asked = |urgent| Message::Encode { call: Call { id: 7, urgent, budget_ms: 0 }, rows: vec![vec![1, 2]] };
    let ready = |ranks| Message::Ready(Model { ranks, ..described.clone() });
    for (clear, set) in [(asked(false), asked(true)), (ready(false), ready(true))] {
        let (clear, set) = (clear.encode(), set.encode());
        let place = clear.iter().zip(&set).position(|(one, other)| one != other).ok_or("the flag changes no byte")?;
        let mut odd = clear.clone();
        *odd.get_mut(place).ok_or("the flag's byte is missing")? = 2;
        assert!(Message::decode(&clear).is_ok() && Message::decode(&set).is_ok());
        assert!(Message::decode(&odd).is_err(), "a flag byte of 2 at {place}");
    }
    Ok(())
}
