use std::sync::Arc;

use sift_testkit::kit::Kit;

use crate::support::{put, reopened};

type Tested = Result<(), Box<dyn std::error::Error>>;

const SHARES: usize = 4;

fn assert_sync_killed_at_every_fourth_write(first: u64) -> Tested {
    let mut kit = Kit::new()?;
    put(&kit, 0, 24);
    let seed = Arc::new(kit.files.faults.restarted());
    kit.collection = reopened(&seed, &kit.clock)?;
    kit.sync()?;
    let changes = seed.faults.changes();
    assert!(changes > 40, "{changes}");
    for crash in (first..changes).step_by(SHARES) {
        let files = Arc::new(kit.files.faults.restarted());
        kit.collection = reopened(&files, &kit.clock)?;
        files.faults.crash_at(crash);
        let ended = kit.sync();
        if files.faults.crashed() {
            let failed = ended.err().map_or_else(String::new, |failure| failure.to_string());
            assert!(failed.ends_with("the process crashed"), "crash {crash}: {failed}");
        } else {
            assert_eq!(
                ended.map(|report| report.failures).ok(),
                Some(0),
                "crash {crash}: a sync that met no crash ends whole"
            );
        }
        let after = Arc::new(files.faults.restarted());
        kit.collection = reopened(&after, &kit.clock)?;
        kit.sync()?;
        assert_eq!(kit.found("ferry")?.len(), 24, "crash {crash}");
    }
    Ok(())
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
