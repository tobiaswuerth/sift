use sift_core::hash::ContentHash;
use sift_core::wire::Damaged;
use sift_proto::lengths::RowLengths;
use sift_proto::wired::Wired;
use sift_proto::worker::{ModelFacts, PictureWindow, WorkerNews};
use sift_testkit::seeded::Seeded;

const LONGEST: usize = 9_000;

const fn stepped(most: u32) -> RowLengths {
    RowLengths { most, step: 16, parts: 32 }
}

fn drawn(seeded: &mut Seeded) -> RowLengths {
    let mut small = |below: u64| u32::try_from(seeded.below(below)).unwrap_or(0);
    let most = small(9_000).saturating_add(1);
    RowLengths { most, step: 1 << small(9), parts: 1 << small(8) }
}

#[test]
fn a_row_is_run_at_a_multiple_of_sixteen_tokens_and_a_long_one_at_a_thirty_second_of_its_power_of_two() {
    let wanted = [
        [1, 16],
        [16, 16],
        [17, 32],
        [500, 512],
        [512, 512],
        [513, 544],
        [1_024, 1_024],
        [1_025, 1_088],
        [2_049, 2_176],
        [4_000, 4_096],
    ];
    let found = wanted.map(|[tokens, _]| [tokens, stepped(4_096).rung(tokens)]);
    assert_eq!(found, wanted);
}

#[test]
fn every_length_has_a_rung_that_holds_it_within_what_the_model_takes() {
    for seed in 0..200 {
        let lengths = drawn(&mut Seeded::new(seed));
        let most = usize::try_from(lengths.most).unwrap_or(usize::MAX);
        let mut before = 0;
        for tokens in 1..=most {
            let rung = lengths.rung(tokens);
            assert!(rung >= tokens && rung <= most && rung >= before, "{lengths:?}: {tokens} at {rung}");
            assert_eq!(lengths.rung(rung), rung, "{lengths:?}: {rung}");
            before = rung;
        }
    }
}

#[test]
fn the_rungs_are_those_that_some_length_is_run_at_each_once_from_the_shortest_on() {
    for seed in 0..200 {
        let mut seeded = Seeded::new(seed);
        let lengths = drawn(&mut seeded);
        let most = usize::try_from(lengths.most).unwrap_or(usize::MAX);
        let fewest = usize::try_from(seeded.below(20)).unwrap_or(0).min(most);
        let mut wanted: Vec<usize> = (fewest.max(1)..=most).map(|tokens| lengths.rung(tokens)).collect();
        wanted.dedup();
        assert_eq!(lengths.rungs(fewest).collect::<Vec<_>>(), wanted, "{lengths:?} from {fewest}");
    }
}

#[test]
fn a_model_that_takes_every_length_runs_a_row_as_long_as_it_is() {
    let every = RowLengths::every(8_192);
    assert!((1..LONGEST).all(|tokens| every.rung(tokens) == tokens));
    assert_eq!((every.stepped(), stepped(8_192).stepped()), (false, true));
    assert_eq!(every.rung(usize::MAX), usize::MAX);
}

#[test]
fn a_model_whose_steps_or_parts_are_no_power_of_two_is_refused() {
    let told = |lengths: RowLengths| {
        let facts = ModelFacts {
            package: ContentHash::of(b"a fictional model"),
            width: 3,
            lengths,
            most_rows: 4,
            sizes: vec![64],
            window: PictureWindow::default(),
            apart: true,
        };
        WorkerNews::Loaded { model: 1, facts, micros: 5 }
    };
    let sound = told(stepped(4_096));
    assert_eq!(WorkerNews::decode(&sound.encode()), Ok(sound));
    let odd = [0, 3, 12, u32::MAX];
    let steps = odd.map(|step| RowLengths { step, ..stepped(4_096) });
    let parts = odd.map(|parts| RowLengths { parts, ..stepped(4_096) });
    for lengths in steps.into_iter().chain(parts) {
        assert_eq!(WorkerNews::decode(&told(lengths).encode()), Err(Damaged), "{lengths:?}");
    }
}
