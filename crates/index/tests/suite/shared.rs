use std::path::Path;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::help::{Alone, Helpers, Stint, Unfinished};
use sift_core::num::{at, thin};
use sift_index::stream::{Allowance, Pouring, Sink, write};
use sift_index::vectors::Extent;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::seeded::Seeded;

use crate::rig::{FOLDER, Rig, Tested};

const WIDTH: u32 = 16;
const ROWS: u32 = 2_000;
const CELLS: usize = 11;
const RUNS: usize = 7;
const TIGHT: Allowance = Allowance { sample_rows: 200, cell_rows: 256, run_rows: 300, shared_bytes: 64 << 20 };

#[derive(Default)]
struct Rounds {
    hands: usize,
    sizes: Mutex<Vec<usize>>,
}

impl Helpers for Rounds {
    fn hands(&self) -> usize {
        self.hands
    }

    fn share(&self, stints: Vec<Stint>) -> Result<(), Unfinished> {
        locked(&self.sizes).push(stints.len());
        Alone.share(stints.into_iter().rev().collect())
    }
}

struct Leaving {
    after: usize,
    rounds: Mutex<usize>,
}

impl Helpers for Leaving {
    fn hands(&self) -> usize {
        2
    }

    fn share(&self, stints: Vec<Stint>) -> Result<(), Unfinished> {
        let mut rounds = locked(&self.rounds);
        if *rounds == self.after {
            return Err(Unfinished { why: "the helpers went home".to_owned() });
        }
        *rounds = rounds.saturating_add(1);
        Alone.share(stints)
    }
}

struct Written {
    bytes: Vec<u8>,
    assigned: Vec<usize>,
    rounds: Vec<usize>,
}

fn seeded(seed: u64) -> Vec<u8> {
    Seeded::new(seed).bytes(at(ROWS).saturating_mul(at(WIDTH)))
}

fn written(codes: &[u8], hands: usize, shared_bytes: usize) -> Result<Written, Failure> {
    let rig = Rig::new();
    let helpers = Arc::new(Rounds { hands, sizes: Mutex::default() });
    let collection = rig.helped(Arc::<Rounds>::clone(&helpers))?;
    let pour = |mut sink: &mut Sink<'_>| codes.chunks_exact(at(WIDTH)).try_for_each(&mut sink);
    let span = Extent { first: 0, rows: thin(codes.len().div_euclid(at(WIDTH))), width: WIDTH };
    let allowance = Allowance { shared_bytes, ..TIGHT };
    write(&Pouring { collection: &collection, io: rig.io(), name: "whole", span, allowance }, &pour)?;
    collection.files().promote("whole")?;
    let path = Path::new(FOLDER).join("whole");
    let bytes = rig.files.read(&path, 0, rig.files.length(&path)?, rig.io().deadline)?;
    let mut assigned = locked(&helpers.sizes).clone();
    let rounds = assigned.split_off(at(span.rows).div_ceil(TIGHT.run_rows));
    Ok(Written { bytes, assigned, rounds })
}

#[test]
fn a_clustered_write_finds_the_cells_of_each_run_of_rows_in_even_lots_one_for_each_hand() -> Tested {
    assert_eq!(written(&seeded(41), 1, TIGHT.shared_bytes)?.assigned, [1; RUNS]);
    assert_eq!(written(&seeded(41), 4, TIGHT.shared_bytes)?.assigned, [4; RUNS]);
    assert_eq!(written(&seeded(41), 1_000, 1)?.assigned, [300, 300, 300, 300, 300, 300, 200]);
    Ok(())
}

#[test]
fn a_clustered_write_hands_its_cells_to_the_helpers_in_rounds_of_their_hands() -> Tested {
    assert_eq!(written(&seeded(41), 1, TIGHT.shared_bytes)?.rounds, [1; CELLS]);
    assert_eq!(written(&seeded(41), 4, TIGHT.shared_bytes)?.rounds, [4, 4, 3]);
    assert_eq!(written(&seeded(41), CELLS, TIGHT.shared_bytes)?.rounds, [CELLS]);
    Ok(())
}

#[test]
fn the_bytes_that_wait_end_a_round_before_the_hands_are_full_and_what_is_left_goes_out_at_the_end() -> Tested {
    assert_eq!(written(&seeded(41), 1_000, 1)?.rounds, [1; CELLS]);
    assert_eq!(written(&seeded(41), 1_000, usize::MAX)?.rounds, [CELLS]);
    assert_eq!(written(&seeded(41), 1_000, 10_000)?.rounds, [3, 4, 3, 1]);
    Ok(())
}

#[test]
fn a_cell_that_fills_whole_runs_goes_out_once_for_each_run_and_not_once_more_for_nothing() -> Tested {
    let twins: Vec<u8> = [7_u8; 16].repeat(1_500);
    assert_eq!(written(&twins, 1, TIGHT.shared_bytes)?.rounds, [1; 5]);
    Ok(())
}

#[test]
fn a_clustered_file_holds_the_same_bytes_whoever_helped_and_in_whatever_order() -> Tested {
    for seed in [41, 43, 47] {
        let alone = written(&seeded(seed), 1, TIGHT.shared_bytes)?.bytes;
        assert_eq!(written(&seeded(seed), 4, TIGHT.shared_bytes)?.bytes, alone, "seed {seed}");
        assert_eq!(written(&seeded(seed), 1_000, usize::MAX)?.bytes, alone, "seed {seed}");
    }
    Ok(())
}

#[test]
fn a_clustered_write_whose_helpers_leave_fails_with_why_and_leaves_no_run_behind() -> Tested {
    for after in 0..RUNS + CELLS.div_ceil(2) {
        assert_nothing_left_after(after)?;
    }
    Ok(())
}

fn assert_nothing_left_after(after: usize) -> Tested {
    let rig = Rig::new();
    let collection = rig.helped(Arc::new(Leaving { after, rounds: Mutex::default() }))?;
    let codes = seeded(41);
    let pour = |mut sink: &mut Sink<'_>| codes.chunks_exact(at(WIDTH)).try_for_each(&mut sink);
    let span = Extent { first: 0, rows: ROWS, width: WIDTH };
    let ended = write(&Pouring { collection: &collection, io: rig.io(), name: "whole", span, allowance: TIGHT }, &pour);
    let said = ended.err().map(|failure| failure.to_string());
    let wanted =
        format!("{}: its clusters could not be made: the helpers went home", Path::new(FOLDER).join("whole").display());
    assert_eq!(said, Some(wanted), "after {after} rounds");
    let left = rig.files.faults.paths();
    assert_eq!(left.iter().filter(|path| path.to_string_lossy().contains(".run-")).count(), 0);
    assert_eq!(left.iter().filter(|path| path.ends_with("whole")).count(), 1);
    Ok(())
}
