use sift_plan::planner::{Happening, Planner};
use sift_plan::reckoning::Directive;

use crate::weighing::{TOTAL, after, held, owes, priced, reads};

struct StayWorld {
    planner: Planner,
    own: Vec<u64>,
    lies: Vec<bool>,
    others: u64,
    late: u64,
    loads: Vec<u32>,
    second: u64,
    idle: Vec<bool>,
}

fn world(told: &[u64], own: &[u64]) -> StayWorld {
    StayWorld {
        planner: priced(told),
        own: own.to_vec(),
        lies: vec![false; own.len()],
        others: 0,
        late: 0,
        loads: vec![0; own.len()],
        second: 0,
        idle: vec![false; own.len()],
    }
}

fn model(at: usize) -> u32 {
    u32::try_from(at).map_or(0, |at| at.saturating_add(1))
}

fn read(world: &mut StayWorld) {
    world.second = world.second.saturating_add(1);
    let lying: u64 = world.own.iter().zip(&world.lies).filter(|(_, lies)| **lies).map(|(own, _)| own).sum();
    let free = TOTAL.saturating_sub(world.others).saturating_sub(lying).saturating_sub(std::mem::take(&mut world.late));
    reads(&mut world.planner, free, after(world.second));
}

fn go(world: &mut StayWorld, seconds: u64, late: u64) {
    for _ in 0..seconds {
        read(world);
        let now = after(world.second);
        for at in 0..world.own.len() {
            let units = if world.idle.get(at) == Some(&true) { 0 } else { 1_000 };
            owes(&mut world.planner, model(at), units, now);
        }
        for one in world.planner.direct(now) {
            let hosting = one.directive.hosting();
            let Some(at) = (0..world.own.len()).find(|at| held(model(*at)) == hosting) else { continue };
            let loads = matches!(one.directive, Directive::Load { .. });
            if let (Some(lies), Some(count)) = (world.lies.get_mut(at), world.loads.get_mut(at)) {
                *lies = loads;
                *count = count.saturating_add(u32::from(loads));
            }
            world.late = if loads { 0 } else { late };
            let told = if loads { Happening::Loaded { hosting } } else { Happening::Unloaded { hosting } };
            world.planner.hear(now, told);
        }
    }
}

fn put_out_by_a_program(world: &mut StayWorld) {
    world.others = 680;
    for _ in 0..10 {
        if world.lies == [true] {
            go(world, 1, 0);
        }
    }
    assert_eq!(world.lies, [false]);
    world.others = 0;
}

#[test]
fn a_form_that_fits_is_loaded_again_after_another_program_took_memory_and_gave_it_back_as_the_form_left() {
    let mut world = world(&[300], &[300]);
    go(&mut world, 5, 0);
    put_out_by_a_program(&mut world);
    go(&mut world, 5, 0);
    assert_eq!((world.lies.as_slice(), world.loads.as_slice()), ([true].as_slice(), [2].as_slice()));
}

#[test]
fn a_form_too_large_for_the_device_is_loaded_twice_however_late_its_memory_comes_back() {
    let mut world = world(&[800], &[950]);
    go(&mut world, 100, 100);
    assert_eq!((world.lies.as_slice(), world.loads.as_slice()), ([false].as_slice(), [2].as_slice()));
}

#[test]
fn a_form_that_grows_beside_a_small_one_is_asked_for_alone_and_not_loaded_without_end() {
    let mut world = world(&[40, 300], &[40, 300]);
    let (mut lain, mut grown) = (0_u32, false);
    for second in 0..200 {
        world.idle = vec![second > 100, false];
        go(&mut world, 1, 0);
        lain = if world.lies.get(1) == Some(&true) { lain.saturating_add(1) } else { 0 };
        grown |= lain > 2;
        world.own = vec![40, if grown { 950 } else { 300 }];
        if second == 100 {
            assert_eq!(world.loads.get(1), Some(&1));
        }
    }
    assert_eq!(world.loads.get(1), Some(&3));
}
