use std::sync::Arc;

use sift_core::time::Clock;
use sift_engine::door::{DOOR, announce, found};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::rig::Tested;

const ROUNDS: u64 = 300;
const MOST_BYTES: usize = 120;
const SEED: u64 = 0x5eed_c0de;

const PIECES: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    "\"",
    ":",
    ",",
    "null",
    "true",
    "-1",
    "1e999",
    "\"\"",
    "\"model\"",
    "\"worker\"",
    "\"ranker\"",
    "\"ranker_worker\"",
    "\"listen\"",
    "\"token\"",
    "\"collections\"",
    "\"folder\"",
    "\"remote\"",
    "\"collection\"",
    "\"address\"",
    "\"con\"",
    "\"a@b\"",
    "\"@\"",
    "\"\\u0000\"",
    "\"\u{202e}\"",
    "\"../x\"",
    "\"A\"",
    "{\"folder\": \"x\"}",
    "{\"remote\": \"h:1\", \"token\": \"t\"}",
    "\n",
    " ",
];

const BASES: &[&str] = &[
    "{}",
    r#"{"model": "m", "worker": "t@h:1", "ranker": "r", "ranker_worker": "u@h:2", "listen": "0.0.0.0:1", "token": "t"}"#,
    r#"{"collections": {"notes": {"folder": "data"}, "team": {"remote": "h:1", "token": "t", "collection": "c"}}}"#,
    r#"{"address": "127.0.0.1:1", "token": "t"}"#,
];

fn at(seeded: &mut Seeded, bound: usize) -> usize {
    usize::try_from(seeded.below(u64::try_from(bound).unwrap_or(1))).unwrap_or(0)
}

fn hostile(seeded: &mut Seeded) -> Vec<u8> {
    if seeded.below(8) == 0 {
        let count = at(seeded, MOST_BYTES);
        return seeded.bytes(count);
    }
    let mut bytes = BASES.get(at(seeded, BASES.len())).copied().unwrap_or("{}").as_bytes().to_vec();
    for _ in 0..seeded.below(4) {
        let place = at(seeded, bytes.len().saturating_add(1));
        match seeded.below(3) {
            0 => bytes.truncate(place),
            1 => {
                let piece = PIECES.get(at(seeded, PIECES.len())).copied().unwrap_or("{");
                bytes.splice(place..place, piece.bytes());
            }
            _ => {
                let flipped = seeded.bytes(1);
                bytes.splice(place..place.saturating_add(1).min(bytes.len()), flipped);
            }
        }
    }
    bytes
}

fn home() -> Home {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    Home::new(std::path::Path::new("hostile-home"), Arc::new(Memory::from(Arc::clone(&clock))), clock)
}

#[test]
fn hostile_configuration_is_refused() -> Tested {
    let mut seeded = Seeded::new(SEED);
    let home = home();
    let (mut read, mut refused) = (0_u32, 0_u32);
    for _ in 0..ROUNDS {
        home.put(CONFIG, &hostile(&mut seeded))?;
        home.put(DOOR, &hostile(&mut seeded))?;
        match home.read() {
            Ok(config) => {
                home.write(&config)?;
                assert_eq!(home.read()?, config);
                read += 1;
            }
            Err(Fault::Failed(reason) | Fault::Refused(reason)) => {
                assert!(reason.contains("sift.json"), "{reason}");
                refused += 1;
            }
            Err(Fault::Unreachable(reason)) => return Err(reason.into()),
        }
        if let Some(door) = found(&home) {
            announce(&home, &door)?;
            assert_eq!(found(&home), Some(door));
        }
    }
    assert!(read > 0 && refused > 0, "{read} read, {refused} refused");
    Ok(())
}
