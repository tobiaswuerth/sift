use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_plan::hosting::{DevicePlace, Hosting, ModelId};
use sift_plan::reckoning::{Directive, due};
use sift_plan::shifts::replanned;
use sift_plan::situation::Standings;
use sift_testkit::seeded::Seeded;

use crate::matrix::run::{Outcome, outcome};
use crate::matrix::tables::{
    BARE, LONE, MAKES, MANY, MIXED, PROCESSOR, PROCESSOR_SLOWER, Rig, SEVERAL, SINGLES, cards,
};
use crate::matrix::{SEEDS, all_at_once, searched_beside_work, searched_from_idle};
use crate::world::{Guess, Interest, Truth, World};
use crate::{GB, RANKING, Sketch, TEXT, card, on, tenths};

const LATE: Guess = Guess { searched: true, off: 0.05 };
const SMALL: Truth = Truth { size: 8, bytes: tenths(17), a_second: 150_000.0, load: Duration::from_secs(60) };
const PLANS: u64 = 3;

const ENOUGH: [Rig; 3] = [
    Rig { processor: Some(64), ..MANY[2] },
    Rig { processor: Some(64), ..MANY[3] },
    Rig { processor: Some(64), ..LONE[1] },
];

const fn on_a_card(hosting: Hosting) -> bool {
    matches!(hosting.device.place, DevicePlace::Card(_))
}

fn loaded(outcome: &Outcome) -> impl Iterator<Item = Hosting> + '_ {
    outcome.told.loads.iter().copied()
}

fn assert_on_cards_alone(rig: &'static Rig) {
    for cell in [all_at_once(rig, SEEDS[0]), searched_beside_work(rig, SEEDS[0])] {
        let run = outcome(&cell);
        let off_cards: BTreeSet<ModelId> =
            loaded(&run).filter(|hosting| !on_a_card(*hosting)).map(|hosting| hosting.model).collect();
        let served: BTreeSet<ModelId> =
            loaded(&run).filter(|hosting| on_a_card(*hosting)).map(|hosting| hosting.model).collect();
        let owed: BTreeSet<ModelId> = run.given.keys().filter(|model| run.fits.contains(model)).copied().collect();
        assert_eq!((rig.name, off_cards, owed.difference(&served).count()), (rig.name, BTreeSet::new(), 0));
    }
}

#[test]
fn with_eight_cards_every_model_lies_on_a_card_and_none_on_the_processor() {
    assert_on_cards_alone(&ENOUGH[0]);
}

#[test]
fn with_sixteen_cards_every_model_lies_on_a_card_and_none_on_the_processor() {
    assert_on_cards_alone(&ENOUGH[1]);
}

#[test]
fn with_a_card_of_a_terabyte_every_model_lies_on_it_and_none_on_the_processor() {
    assert_on_cards_alone(&ENOUGH[2]);
}

fn assert_on_as_many_cards(rig: &'static Rig, cards_held: usize) {
    let run = outcome(&searched_from_idle(rig, SEEDS[0]));
    let devices: BTreeSet<_> = loaded(&run).map(|hosting| hosting.device).collect();
    let models: BTreeSet<_> = loaded(&run).map(|hosting| hosting.model).collect();
    assert_eq!((rig.name, models.len(), devices.len()), (rig.name, 2, cards_held), "{:?}", run.told.loads);
}

#[test]
fn two_small_models_lie_together_on_the_one_card_there_is() {
    for rig in [&SINGLES[3], &SINGLES[6], &LONE[1]] {
        assert_on_as_many_cards(rig, 1);
    }
}

#[test]
fn two_small_models_sought_at_once_load_side_by_side_where_two_cards_are_free() {
    for rig in [&MANY[0], &MANY[2], &MIXED[0], &SEVERAL[1]] {
        assert_on_as_many_cards(rig, 2);
    }
}

fn late(cards_there: &[u64], interest: Interest) -> World {
    let mut world = World::new(1);
    world.pace.tick = Duration::from_secs(1);
    for (number, size) in (0..).zip(cards_there) {
        world = world.device(card(number), size.saturating_mul(GB));
    }
    for (number, _) in (0..).zip(cards_there) {
        let guess = Guess { searched: interest == Interest::Searched, ..LATE };
        world = world.priced(on(TEXT, card(number)), SMALL, guess);
    }
    world
}

const LATE_SHAPES: [&[u64]; 4] = [&[24, 24], &[24; 4], &[4, 48], &[48, 12, 4]];
const LATE_MANY: [&[u64]; 2] = [&[24; 8], &[24; 16]];

fn assert_one_copy_for_a_search(shape: &[u64]) {
    let mut world = late(shape, Interest::Searched);
    world.search(TEXT, Duration::from_mins(10));
    world.run(Duration::from_mins(2));
    assert_eq!((shape, world.told.loads.len(), world.told.searched.len()), (shape, 1, 1));
}

fn assert_one_copy_for_one_call(shape: &[u64]) {
    let mut world = late(shape, Interest::Unsearched);
    world.work(TEXT, 1_000, 10.0);
    world.run(Duration::from_mins(2));
    assert_eq!((shape, world.told.loads.len(), world.waiting(TEXT)), (shape, 1, 0));
}

fn assert_several_copies_for_much_work(shape: &[u64]) {
    let mut world = late(shape, Interest::Unsearched);
    world.work(TEXT, 400_000_000, 1_000_000.0);
    world.run(Duration::from_secs(90));
    let held: BTreeSet<_> = world.told.loads.iter().map(|hosting| hosting.device).collect();
    assert!(held.len() > 1, "{shape:?}: {:?}", world.told.loads);
}

#[test]
fn a_search_never_has_a_second_copy_loaded_because_the_first_loads_late() {
    for shape in LATE_SHAPES {
        assert_one_copy_for_a_search(shape);
    }
}

#[test]
fn a_search_on_many_cards_never_has_a_second_copy_loaded_because_the_first_loads_late() {
    for shape in LATE_MANY {
        assert_one_copy_for_a_search(shape);
    }
}

#[test]
fn work_of_one_call_never_has_a_second_copy_loaded_because_the_first_loads_late() {
    for shape in LATE_SHAPES.into_iter().chain(LATE_MANY) {
        assert_one_copy_for_one_call(shape);
    }
}

#[test]
fn a_model_with_work_for_several_cards_lies_on_several_of_them() {
    for shape in LATE_SHAPES {
        assert_several_copies_for_much_work(shape);
    }
}

#[test]
fn a_model_with_work_for_eight_cards_lies_on_several_of_them() {
    assert_several_copies_for_much_work(LATE_MANY[0]);
}

#[test]
fn a_model_with_work_for_sixteen_cards_lies_on_several_of_them() {
    assert_several_copies_for_much_work(LATE_MANY[1]);
}

const fn kept(total: u64) -> u64 {
    total.saturating_sub(total / 10)
}

fn sketched(rig: &Rig) -> Sketch {
    let mut sketch = Sketch::new();
    for (device, total) in cards(rig) {
        sketch = sketch.device(device, kept(total));
        let slower = if device == PROCESSOR { PROCESSOR_SLOWER } else { 1.0 };
        for make in &MAKES {
            for grade in make.grades {
                let gigabytes = Duration::from_millis(grade.tenths.saturating_mul(100)).as_secs_f64();
                let load = Duration::from_secs(grade.load).as_secs_f64();
                let shape = [gigabytes, grade.a_second / slower, load];
                sketch = sketch.footing(on(make.model, device), grade.size, shape);
            }
        }
    }
    sketch
}

fn owed(mut sketch: Sketch, seeded: &mut Seeded) -> Sketch {
    sketch.situation.backlogs.clear();
    sketch.situation.wanted.clear();
    sketch.situation.pressing.clear();
    for make in &MAKES {
        if seeded.below(4) > 0 {
            let rows = make.grades.last().map_or(1, |grade| u64::from(grade.size));
            let units = seeded.below(make.row.saturating_mul(rows).saturating_mul(100)).saturating_add(1);
            let worth = Duration::from_millis(seeded.below(1_000_000).saturating_add(1)).as_secs_f64();
            sketch = sketch.backlog(make.model, units, worth);
        }
    }
    if seeded.below(2) > 0 {
        sketch = sketch.sought(TEXT).sought(RANKING);
    }
    sketch
}

fn held_after(sketch: &mut Sketch) -> BTreeMap<Hosting, u64> {
    let planned = replanned(&sketch.situation, &Standings::of(&sketch.situation.loaded), 0.1);
    for directive in due(&sketch.situation, &planned.standings) {
        match directive {
            Directive::Load { hosting, size } => sketch.situation.loaded.insert(hosting, size),
            Directive::Unload { hosting } => sketch.situation.loaded.remove(&hosting),
        };
    }
    let bytes = |(hosting, size): (&Hosting, &u32)| {
        (*hosting, sketch.situation.footing(*hosting, *size).map_or(u64::MAX, |footing| footing.bytes))
    };
    sketch.situation.loaded.iter().map(bytes).collect()
}

fn assert_plans_keep_the_tenth(rig: &Rig, seed: u64) {
    let mut seeded = Seeded::new(seed);
    let mut sketch = sketched(rig);
    for round in 0..PLANS {
        sketch = owed(sketch, &mut seeded);
        let held = held_after(&mut sketch);
        for (device, total) in cards(rig) {
            let on = held.iter().filter(|(hosting, _)| hosting.device == device);
            let asked = on.map(|(_, bytes)| *bytes).fold(0, u64::saturating_add);
            assert!(asked <= kept(total), "{} seed {seed} round {round} {device:?}: {asked}", rig.name);
        }
    }
}

fn assert_every_seed_keeps_the_tenth<'a>(rigs: impl Iterator<Item = &'a Rig>) {
    for rig in rigs {
        for seed in SEEDS {
            assert_plans_keep_the_tenth(rig, seed);
        }
    }
}

#[test]
fn no_plan_asks_of_one_card_or_the_processor_more_than_it_holds_less_the_tenth_kept_free() {
    assert_every_seed_keeps_the_tenth(BARE.iter().chain(&LONE).chain(&SINGLES));
}

#[test]
fn no_plan_asks_of_one_of_several_devices_more_than_it_holds_less_the_tenth_kept_free() {
    assert_every_seed_keeps_the_tenth(MIXED.iter().chain(&SEVERAL));
}

#[test]
fn no_plan_asks_of_one_of_two_or_four_equal_cards_more_than_it_holds_less_the_tenth_kept_free() {
    assert_every_seed_keeps_the_tenth(MANY[..2].iter());
}

fn served(run: &Outcome) -> BTreeSet<ModelId> {
    run.told.done.iter().filter(|(_, units)| **units > 0).map(|(model, _)| *model).collect()
}

fn assert_no_fewer_on_a_larger(chain: &[&'static Rig], seed: u64) {
    let mut before: Option<(&str, BTreeSet<ModelId>, usize)> = None;
    for rig in chain {
        let run = outcome(&searched_beside_work(rig, seed));
        let now = served(&run);
        if let Some((smaller, fewer, unanswered)) = before {
            let lost: Vec<_> = fewer.difference(&now).collect();
            assert_eq!((smaller, rig.name, seed, lost), (smaller, rig.name, seed, Vec::new()));
            assert!(run.unanswered <= unanswered, "{smaller} to {}: {} unanswered", rig.name, run.unanswered);
        }
        before = Some((rig.name, now, run.unanswered));
    }
}

#[test]
fn a_larger_card_never_serves_fewer_models_than_a_smaller_one() {
    let chain = [&LONE[0], &SINGLES[0], &SINGLES[2], &SINGLES[5], &SINGLES[6], &LONE[1]];
    for seed in SEEDS {
        assert_no_fewer_on_a_larger(&chain, seed);
    }
}

const MORE_CARDS: [&Rig; 5] = [&SINGLES[5], &MANY[0], &MANY[1], &MANY[2], &MANY[3]];

#[test]
fn more_cards_never_serve_fewer_models_than_fewer_cards() {
    assert_no_fewer_on_a_larger(&MORE_CARDS, SEEDS[0]);
}

#[test]
fn more_cards_never_serve_fewer_models_than_fewer_cards_with_a_second_seed() {
    assert_no_fewer_on_a_larger(&MORE_CARDS, SEEDS[1]);
}

#[test]
fn more_cards_never_serve_fewer_models_than_fewer_cards_with_a_third_seed() {
    assert_no_fewer_on_a_larger(&MORE_CARDS, SEEDS[2]);
}

#[test]
fn a_larger_processor_and_a_card_beside_it_never_serve_fewer_models() {
    let processors = [&BARE[0], &SEVERAL[4], &BARE[1]];
    let beside = [&BARE[0], &SEVERAL[5]];
    for seed in SEEDS {
        assert_no_fewer_on_a_larger(&processors, seed);
        assert_no_fewer_on_a_larger(&beside, seed);
    }
}
