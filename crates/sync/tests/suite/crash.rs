use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_store::failure::Failure;
use sift_sync::Report;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, encoded_sync};

use crate::joining::assert_vectors;
use crate::numberless::put_void;
use crate::support::{put, rows, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const SHARES: usize = 4;

type Synced<'a> = &'a (dyn Fn(&Kit) -> Result<Report, Failure> + Sync);

fn killed(kit: &Kit, crash: u64, synced: Synced<'_>) -> Result<Kit, Box<dyn std::error::Error>> {
    let files = Arc::new(kit.files.faults.restarted());
    let dying = kit.again(&files)?;
    files.faults.crash_at(crash);
    let ended = synced(&dying);
    if files.faults.crashed() {
        let failed = ended.err().map_or_else(String::new, |failure| failure.to_string());
        assert!(failed.ends_with("the process crashed"), "crash {crash}: {failed}");
    } else {
        let failures = ended.map(|report| report.failures).ok();
        assert_eq!(failures, Some(0), "crash {crash}: a sync that met no crash ends whole");
    }
    drop(dying);
    kit.again(&Arc::new(files.faults.restarted()))
}

fn writes(kit: &Kit, synced: Synced<'_>) -> Result<u64, Box<dyn std::error::Error>> {
    let clean = Arc::new(kit.files.faults.restarted());
    synced(&kit.again(&clean)?)?;
    Ok(clean.faults.changes())
}

fn assert_sync_killed_at_every_fourth_write(first: u64) -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 24);
    let changes = writes(&kit, &Kit::sync)?;
    assert!(changes > 40, "{changes}");
    for crash in (first..changes).step_by(SHARES) {
        let opened = killed(&kit, crash, &Kit::sync)?;
        opened.sync()?;
        assert_eq!(opened.found("ferry")?.len(), 24, "crash {crash}");
    }
    Ok(())
}

fn encoded_after(kit: &Kit, crash: u64, synced: Synced<'_>) -> Tested {
    let opened = killed(kit, crash, synced)?;
    let report = synced(&opened)?;
    assert_eq!((report.meaning, vectors(&opened), rows(&opened)), (None, 7, 7), "crash {crash}");
    assert_vectors(&opened)
}

fn assert_encoding_killed_at_every_fourth_write(first: u64) -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 6);
    put_void(&kit, 1);
    let manner = Manner { numberless: Some("void".to_owned()), ..Manner::default() };
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("m", manner));
    let synced = |held: &Kit| encoded_sync(held, &encoder, Duration::ZERO);
    let changes = writes(&kit, &synced)?;
    assert!(changes > 40, "{changes}");
    let crashes: Vec<u64> = (first..changes).step_by(SHARES).collect();
    let lane = |number: usize| -> Result<(), String> {
        let mut own = crashes.iter().skip(number).step_by(SHARES);
        own.try_for_each(|crash| encoded_after(&kit, *crash, &synced).map_err(|failure| failure.to_string()))
    };
    std::thread::scope(|scope| -> Tested {
        let lanes: Vec<_> = (0..SHARES).map(|number| scope.spawn(move || lane(number))).collect();
        for running in lanes {
            running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        }
        Ok(())
    })
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_first_leaves_a_state_the_next_sync_completes() -> Tested {
    assert_sync_killed_at_every_fourth_write(0)
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_second_leaves_a_state_the_next_sync_completes() -> Tested {
    assert_sync_killed_at_every_fourth_write(1)
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_third_leaves_a_state_the_next_sync_completes() -> Tested {
    assert_sync_killed_at_every_fourth_write(2)
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_fourth_leaves_a_state_the_next_sync_completes() -> Tested {
    assert_sync_killed_at_every_fourth_write(3)
}

#[test]
fn a_sync_with_a_model_killed_at_every_fourth_write_from_the_first_leaves_each_vector_with_its_passage() -> Tested {
    assert_encoding_killed_at_every_fourth_write(0)
}

#[test]
fn a_sync_with_a_model_killed_at_every_fourth_write_from_the_second_leaves_each_vector_with_its_passage() -> Tested {
    assert_encoding_killed_at_every_fourth_write(1)
}

#[test]
fn a_sync_with_a_model_killed_at_every_fourth_write_from_the_third_leaves_each_vector_with_its_passage() -> Tested {
    assert_encoding_killed_at_every_fourth_write(2)
}

#[test]
fn a_sync_with_a_model_killed_at_every_fourth_write_from_the_fourth_leaves_each_vector_with_its_passage() -> Tested {
    assert_encoding_killed_at_every_fourth_write(3)
}
