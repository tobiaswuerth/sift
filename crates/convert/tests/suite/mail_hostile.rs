use sift_proto::block::fits;
use sift_proto::readout::{Body, Readout};
use sift_testkit::seeded::Seeded;

use crate::mail_build::{attached, eml, forwarded, headed, mixed, read_mail, read_outlook};
use crate::mail_msg_parts::forwarding;
use crate::office::Tested;

const ROUNDS: usize = 300;
const MEGABYTE: usize = 1 << 20;

fn below(random: &mut Seeded, bound: usize) -> usize {
    usize::try_from(random.below(u64::try_from(bound).unwrap_or(1))).unwrap_or(0)
}

fn mutated(random: &mut Seeded, base: &[u8]) -> Vec<u8> {
    let mut bytes = base.to_vec();
    let position = below(random, bytes.len());
    let change = u8::try_from(random.below(255)).unwrap_or(0).saturating_add(1);
    if let Some(byte) = bytes.get_mut(position) {
        *byte ^= change;
    }
    bytes
}

pub(crate) fn hostile(random: &mut Seeded, round: usize, valid: &[u8]) -> Vec<u8> {
    match round.checked_rem(4) {
        Some(0) => mutated(random, valid),
        Some(1) => {
            let count = below(random, 128);
            random.bytes(count)
        }
        Some(2) => valid.get(..below(random, valid.len())).unwrap_or_default().to_vec(),
        _ => {
            let once = mutated(random, valid);
            mutated(random, &once)
        }
    }
}

pub(crate) fn sound(result: Tested<Vec<Readout>>) -> bool {
    match result {
        Ok(readouts) => readouts.iter().all(|readout| match &readout.body {
            Body::Blocks(pieces) => fits(pieces),
            Body::Raw(_) | Body::Refused(_) | Body::Unread(_) => true,
        }),
        Err(reason) => !reason.to_string().is_empty(),
    }
}

pub(crate) fn violations(random: &mut Seeded, valid: &[u8], read: fn(Vec<u8>) -> Tested<Vec<Readout>>) -> Vec<usize> {
    let mut found = Vec::new();
    for round in 0..ROUNDS {
        if !sound(read(hostile(random, round, valid))) {
            found.push(round);
        }
    }
    found
}

fn valid_mail() -> Vec<u8> {
    let inner = mixed(
        "inside",
        &headed(&[("Subject", "Inner note")]),
        "Inner words.",
        &[attached("deep.txt", "text/plain", b"Deep\n")],
    );
    let parts = [attached("notes.txt", "text/plain", b"Attached words.\n"), forwarded(Some("fwd.eml"), &inner)];
    mixed("outer", &headed(&[("Cc", "Cy Dunn <cy@example.net>")]), "Outer words.", &parts)
}

#[test]
fn hostile_mail_is_read_or_refused() {
    assert_eq!(violations(&mut Seeded::new(0x6d41_0301), &valid_mail(), read_mail), Vec::<usize>::new());
}

#[test]
fn hostile_outlook_messages_are_read_or_refused() -> Tested<()> {
    assert_eq!(violations(&mut Seeded::new(0x6d41_0302), &forwarding()?, read_outlook), Vec::<usize>::new());
    Ok(())
}

#[test]
fn a_header_of_a_megabyte_is_read_or_refused_without_a_panic() {
    let long = "a".repeat(MEGABYTE);
    let result = read_mail(eml(&headed(&[("Subject", &long)]), "Short body.\r\n"));
    assert!(sound(result));
}

#[test]
fn a_body_of_a_megabyte_is_read_or_refused_without_a_panic() {
    let long = "word ".repeat(MEGABYTE / 5);
    assert!(sound(read_mail(eml(&headed(&[]), &long))));
}

#[test]
fn an_empty_file_is_not_a_message() -> Tested<()> {
    let reason = read_mail(Vec::new()).err().ok_or("a refusal")?.to_string();
    let outlook = read_outlook(Vec::new()).err().ok_or("a refusal")?.to_string();
    let expected = (
        "is not a message that can be read".to_owned(),
        "is not an Outlook message that can be read: Invalid CFB file (0 bytes is too small)".to_owned(),
    );
    assert_eq!((reason, outlook), expected);
    Ok(())
}

#[test]
fn bytes_that_are_no_message_are_refused() -> Tested<()> {
    let reason = read_mail(b"\x00\x01\x02 no header at all \xFF\xFE".to_vec()).err().ok_or("a refusal")?;
    assert_eq!(reason.to_string(), "is not a message that can be read");
    Ok(())
}
