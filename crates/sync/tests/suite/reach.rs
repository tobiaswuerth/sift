use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::Encoder;
use sift_sync::promise::at_hand;
use sift_sync::{Heard, Plan, watched};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::memory::{set_free, stalled_write};
use sift_testkit::seeded::Seeded;
use sift_testkit::tree::Tree;

use crate::support::{plan, put, rows, segments, sized, vectors, without_room};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const LEFT_BY_THE_MERGE: u32 = 168;

struct Waited {
    at_the_words: Vec<usize>,
    encoded: u64,
    fed: u64,
}

fn lay(kit: &Kit, rounds: usize) -> Tested {
    for round in 0..rounds {
        put(kit, round.saturating_mul(3), 3);
        assert_eq!(sized(kit, 3)?.added, 3, "round {round}");
    }
    Ok(())
}

fn encoded_after_a_pause(kit: &Kit, segment_rows: usize) -> Result<Waited, Box<dyn std::error::Error>> {
    let fake = Arc::new(Fake::with("m", Manner { pausing_bulk_at: Some(0), ..Manner::default() }));
    let seen = Mutex::new(Vec::new());
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Words(_)) {
            locked(&seen).push(segments(kit));
            fake.resume();
        }
    };
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(segment_rows, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    let at_the_words = locked(&seen).clone();
    Ok(Waited { at_the_words, encoded: report.encoded, fed: fake.encoded().rows })
}

#[test]
fn segments_beyond_the_reach_of_the_encoding_merge_while_they_wait_and_every_passage_is_encoded_once() -> Tested {
    let kit = Kit::new()?;
    lay(&kit, 63)?;
    assert_eq!((segments(&kit), rows(&kit), vectors(&kit)), (14, 189, 0));
    put(&kit, 189, 3);
    let waited = encoded_after_a_pause(&kit, 4)?;
    assert_eq!(waited.at_the_words, [8]);
    assert_eq!((waited.encoded, waited.fed, rows(&kit), vectors(&kit)), (192, 192, 192, 192));
    Ok(())
}

#[test]
fn the_encoding_takes_segments_until_their_rows_reach_sixteen_segments_worth_and_no_further() -> Tested {
    let kit = Kit::new()?;
    lay(&kit, 55)?;
    assert_eq!((segments(&kit), rows(&kit), vectors(&kit)), (13, 165, 0));
    put(&kit, 165, 3);
    let waited = encoded_after_a_pause(&kit, 9)?;
    assert_eq!(waited.at_the_words, [7]);
    assert_eq!((waited.encoded, waited.fed, rows(&kit), vectors(&kit)), (168, 168, 168, 168));
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stand {
    segments: usize,
    vectors: u32,
    fed: u64,
}

#[derive(Default)]
struct Watched {
    as_the_merge_went_on: Option<Stand>,
    at_the_words: Vec<usize>,
}

#[test]
fn the_encoding_takes_no_segment_of_a_merge_held_in_its_middle_and_every_passage_is_encoded_once() -> Tested {
    let laid = Kit::new()?;
    lay(&laid, 63)?;
    put(&laid, 189, 3);
    let kit = without_room(&laid)?;
    assert_eq!(sized(&kit, 3)?.added, 3);
    assert_eq!((segments(&kit), rows(&kit), vectors(&kit)), (15, 192, 0));
    set_free(&kit.files.faults, u64::MAX);
    let merge = stalled_write(&kit.files.faults, ".lex");
    let fake = Arc::new(Fake::with("m", Manner { pausing_bulk_at: Some(0), ..Manner::default() }));
    let seen = Mutex::new(Watched::default());
    let hear = |heard: Heard| {
        if !merge.met() {
            return;
        }
        fake.resume();
        let mut seen = locked(&seen);
        if matches!(heard, Heard::Words(_)) {
            seen.at_the_words.push(segments(&kit));
        }
        if seen.as_the_merge_went_on.is_none() && vectors(&kit) >= LEFT_BY_THE_MERGE {
            let stand = Stand { segments: segments(&kit), vectors: vectors(&kit), fed: fake.encoded().rows };
            seen.as_the_merge_went_on = Some(stand);
            merge.end();
        }
    };
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(4, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    let seen = locked(&seen);
    assert_eq!(seen.as_the_merge_went_on, Some(Stand { segments: 15, vectors: 168, fed: 168 }));
    assert_eq!(seen.at_the_words, [8]);
    assert_eq!((report.encoded, fake.encoded().rows, rows(&kit), vectors(&kit)), (192, 192, 192, 192));
    Ok(())
}

#[test]
fn merges_and_the_encoding_race_over_the_same_segments_and_every_passage_gets_one_vector() -> Tested {
    let mut random = Seeded::new(41);
    for round in 0..12 {
        let kit = Kit::new()?;
        let laid = usize::try_from(random.below(40))?;
        lay(&kit, laid)?;
        let more = usize::try_from(random.below(30))?.saturating_add(1);
        put(&kit, laid.saturating_mul(3), more);
        let segment_rows = usize::try_from(random.below(6))?.saturating_add(1);
        let waited = encoded_after_a_pause(&kit, segment_rows)?;
        let all = u32::try_from(laid.saturating_mul(3).saturating_add(more))?;
        assert_eq!((waited.encoded, waited.fed), (u64::from(all), u64::from(all)), "round {round}");
        assert_eq!((rows(&kit), vectors(&kit)), (all, all), "round {round}");
    }
    Ok(())
}
