use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::prices::{Price, Prices};
use sift_plan::stay::SearchGaps;
use sift_testkit::seeded::Seeded;

use crate::world::{Told, Truth, UNREAD, World, came, group_of, offer, went};
use crate::{RANKING, TEXT, card, on};

use super::loads::{Guessed, Models, Workload};
use super::stays::{SearchStays, waits_for_a_stay};
use super::tables::{
    Churn, Grade, MAKES, Make, PROCESSOR, PROCESSOR_LOAD, PROCESSOR_SLOWER, Reading, Rig, cards, gigabytes, make,
};
use super::watch::Watch;

const LONGEST_TICK: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_secs(5);
const JITTER_MS: u64 = 40;

#[derive(Clone, Copy)]
pub(crate) struct Cell {
    pub(crate) rig: &'static Rig,
    pub(crate) models: &'static Models,
    pub(crate) workload: &'static Workload,
    pub(crate) guessed: Guessed,
    pub(crate) seed: u64,
}

pub(crate) struct Outcome {
    pub(crate) told: Told,
    pub(crate) given: BTreeMap<ModelId, u64>,
    pub(crate) waiting: BTreeMap<ModelId, u64>,
    pub(crate) fits: BTreeSet<ModelId>,
    pub(crate) unanswered: usize,
    pub(crate) search_bound: Duration,
    pub(crate) late: Option<Duration>,
}

#[derive(Clone, Copy)]
enum Act {
    Work { model: ModelId, units: u64, worth: f64 },
    Search,
    Take { card: u32, thirds: u64 },
    Come { card: u32, gigabytes: u64 },
    Go { card: u32 },
}

pub(crate) struct Stage {
    pub(crate) cell: Cell,
    pub(crate) world: World,
    pub(crate) totals: BTreeMap<DeviceId, u64>,
    pub(crate) grades: BTreeMap<Hosting, Vec<(Truth, u64)>>,
    seeded: Seeded,
    gaps: BTreeMap<ModelId, SearchGaps>,
    pub(crate) stays: SearchStays,
}

fn factors(guessed: Guessed, seeded: &mut Seeded) -> (f64, u64, u64) {
    let mut drawn = || Duration::from_millis(500_u64.saturating_add(seeded.below(1_500))).as_secs_f64();
    match guessed {
        Guessed::Exact => (1.0, 1, 1),
        Guessed::Mixed => (drawn(), 1, 1),
        Guessed::Slow => (10.0, 1, 1),
        Guessed::Fast => (0.1, 1, 1),
        Guessed::Large => (1.0, 10, 1),
        Guessed::Small => (1.0, 1, 10),
    }
}

pub(crate) fn truth(grade: Grade, device: DeviceId) -> Truth {
    let processor = device == PROCESSOR;
    let slower = if processor { PROCESSOR_SLOWER } else { 1.0 };
    let load = if processor { PROCESSOR_LOAD } else { Duration::from_secs(grade.load) };
    Truth { size: grade.size, bytes: crate::tenths(grade.tenths), a_second: grade.a_second / slower, load }
}

fn hosted(stage: &mut Stage, device: DeviceId, make: &Make) {
    let (off, more, less) = factors(stage.cell.guessed, &mut stage.seeded);
    let truths: Vec<Truth> = make.grades.iter().map(|grade| truth(*grade, device)).collect();
    let told: Vec<Price> = truths
        .iter()
        .map(|truth| Price {
            size: truth.size,
            bytes: truth.bytes.saturating_mul(more).checked_div(less).unwrap_or(0),
            each: off / truth.a_second,
            built: true,
        })
        .collect();
    let load = truths.iter().map(|truth| truth.load).max().unwrap_or_default().mul_f64(off);
    let hosting = on(make.model, device);
    stage.grades.insert(hosting, truths.iter().copied().zip(told.iter().map(|price| price.bytes)).collect());
    let group = group_of(make.model);
    let prices = Prices { group, searched: make.searched, sizes: told, load, build: Duration::ZERO };
    offer(&mut stage.world, hosting, truths, prices);
}

fn arrive(stage: &mut Stage, device: DeviceId, total: u64) {
    stage.totals.insert(device, total);
    came(&mut stage.world, device, total);
    for make in MAKES.iter().filter(|make| stage.cell.models.offered.contains(&make.model)) {
        hosted(stage, device, make);
    }
}

fn staged(cell: Cell) -> Stage {
    let mut world = World::new(cell.seed);
    world.pace.jitter = JITTER_MS;
    if cell.rig.reading == Reading::CardsAlone {
        world.unread.insert(PROCESSOR);
    }
    world.pace.rows = MAKES.iter().map(|make| (make.model, make.row)).collect();
    let seeded = Seeded::new(cell.seed.wrapping_add(100));
    let mut stage = Stage {
        cell,
        world,
        totals: BTreeMap::new(),
        grades: BTreeMap::new(),
        seeded,
        gaps: BTreeMap::new(),
        stays: SearchStays::default(),
    };
    let absent = match cell.rig.churn {
        Churn::Comes { card: number, .. } => Some(card(number)),
        Churn::Steady | Churn::Held { .. } | Churn::Filled { .. } | Churn::Taken { .. } | Churn::Goes { .. } => None,
    };
    for (device, total) in cards(cell.rig).filter(|(device, _)| Some(*device) != absent) {
        arrive(&mut stage, device, total);
    }
    if let Churn::Held { card: number, thirds } = cell.rig.churn {
        act(&mut stage, Act::Take { card: number, thirds });
    }
    if let Churn::Filled { card: number, spare } = cell.rig.churn {
        let total = stage.totals.get(&card(number)).copied().unwrap_or(0);
        stage.world.others(card(number), total.saturating_sub(gigabytes(spare)));
    }
    stage
}

fn script(cell: Cell) -> Vec<(u64, Act)> {
    let offered = |model: &ModelId| cell.models.offered.contains(model);
    let mut script: Vec<(u64, Act)> = Vec::new();
    for bulk in cell.workload.bulk.iter().filter(|bulk| offered(&bulk.model)) {
        let speed = make(bulk.model).grades.last().map_or(1.0, |grade| grade.a_second);
        let units = Duration::from_secs(bulk.seconds).mul_f64(speed).as_secs();
        script.push((bulk.at, Act::Work { model: bulk.model, units, worth: bulk.worth }));
    }
    script.extend(cell.workload.searches.iter().map(|at| (*at, Act::Search)));
    match cell.rig.churn {
        Churn::Steady | Churn::Held { .. } | Churn::Filled { .. } => {}
        Churn::Taken { card, thirds, at, back } => {
            script.push((at, Act::Take { card, thirds }));
            script.push((back, Act::Take { card, thirds: 0 }));
        }
        Churn::Comes { card, gigabytes, at } => script.push((at, Act::Come { card, gigabytes })),
        Churn::Goes { card, at } => script.push((at, Act::Go { card })),
    }
    script.sort_by_key(|(at, _)| *at);
    script
}

pub(crate) fn budget(stage: &Stage, device: DeviceId) -> u64 {
    let total = stage.totals.get(&device).copied().unwrap_or(0);
    let others = stage.world.others.get(&device).copied().unwrap_or(0);
    total.saturating_sub(others).saturating_sub(total / 10)
}

pub(crate) fn fitting(stage: &Stage, model: ModelId) -> impl Iterator<Item = (DeviceId, Truth)> + '_ {
    let of = stage.grades.iter().filter(move |(hosting, _)| hosting.model == model);
    of.flat_map(move |(hosting, grades)| {
        let room = budget(stage, hosting.device);
        let offered = if stage.world.unread.contains(&hosting.device) { UNREAD } else { room };
        let fits = grades.iter().filter(move |(truth, told)| truth.bytes <= room && *told <= offered);
        fits.map(|(truth, _)| (hosting.device, *truth))
    })
}

fn search(stage: &mut Stage) {
    for model in [TEXT, RANKING] {
        if fitting(stage, model).next().is_none() {
            continue;
        }
        let gaps = stage.gaps.entry(model).or_default();
        gaps.mark(stage.world.now);
        let stay = gaps.stay();
        stage.stays.begin(model, stage.world.now, stay);
        stage.world.search(model, stay);
    }
}

fn act(stage: &mut Stage, act: Act) {
    match act {
        Act::Work { model, units, worth } => stage.world.work(model, units, worth),
        Act::Search => search(stage),
        Act::Take { card: number, thirds } => {
            let total = stage.totals.get(&card(number)).copied().unwrap_or(0);
            stage.world.others(card(number), total.saturating_mul(thirds) / 3);
        }
        Act::Come { card: number, gigabytes: size } => arrive(stage, card(number), gigabytes(size)),
        Act::Go { card: number } => {
            let device = card(number);
            stage.totals.remove(&device);
            stage.grades.retain(|hosting, _| hosting.device != device);
            went(&mut stage.world, device);
        }
    }
}

struct Slowest {
    speed: f64,
    load: Duration,
    call: Duration,
}

fn slowest(stage: &Stage, model: ModelId) -> Option<Slowest> {
    let truths = || fitting(stage, model).map(|(_, truth)| truth);
    let row = Duration::from_secs(make(model).row);
    let call = |truth: Truth| row.saturating_mul(truth.size).div_f64(truth.a_second);
    Some(Slowest {
        speed: truths().map(|truth| truth.a_second).min_by(f64::total_cmp)?,
        load: truths().map(|truth| truth.load).max()?,
        call: truths().map(call).max()?,
    })
}

struct Bounds {
    work: Duration,
    search: Duration,
}

fn bounds(stage: &Stage, given: &BTreeMap<ModelId, u64>) -> Bounds {
    let mut work = Duration::from_mins(1);
    let mut loads = Duration::ZERO;
    let mut call = Duration::ZERO;
    for model in stage.cell.models.offered {
        let Some(Slowest { speed, load, call: longest }) = slowest(stage, *model) else { continue };
        let all = Duration::from_secs(given.get(model).copied().unwrap_or(0));
        work = work.saturating_add(all.div_f64(speed).saturating_mul(2)).saturating_add(load.saturating_mul(10));
        loads = loads.saturating_add(load);
        call = call.max(longest);
    }
    let search = Duration::from_secs(5).saturating_add(loads).saturating_add(call.saturating_mul(2));
    Bounds { work, search }
}

fn finished(stage: &Stage) -> bool {
    let done = |model: &ModelId| {
        let waits = stage.world.waiting(*model) > 0
            || stage.world.asked.get(model).is_some_and(|asked| !asked.is_empty())
            || stage.totals.keys().any(|device| {
                crate::world::busy_on(&stage.world, *device).is_some_and(|hosting| hosting.model == *model)
            });
        !waits || fitting(stage, *model).next().is_none()
    };
    stage.cell.models.offered.iter().all(done)
}

fn outcome_of(stage: Stage, given: BTreeMap<ModelId, u64>, late: Option<Duration>, faults: Vec<String>) -> Outcome {
    let offered = stage.cell.models.offered;
    let fits = offered.iter().copied().filter(|model| fitting(&stage, *model).next().is_some()).collect();
    let waiting = offered.iter().map(|model| (*model, stage.world.waiting(*model))).collect();
    let answerable = |model: &&ModelId| fitting(&stage, **model).next().is_some();
    let asked = stage.world.asked.keys().filter(answerable);
    let unanswered = asked.map(|model| stage.world.asked.get(model).map_or(0, Vec::len)).sum();
    let search_bound = bounds(&stage, &given).search;
    let mut told = stage.world.told;
    told.faults.extend(faults);
    Outcome { told, given, waiting, fits, unanswered, search_bound, late }
}

pub(crate) fn outcome(cell: &Cell) -> Outcome {
    let mut stage = staged(*cell);
    let script = script(*cell);
    let mut given: BTreeMap<ModelId, u64> = BTreeMap::new();
    for (_, one) in &script {
        if let Act::Work { model, units, .. } = one {
            let owed = given.entry(*model).or_default();
            *owed = owed.saturating_add(*units);
        }
    }
    let mut watch = Watch::default();
    let mut due = script.iter().peekable();
    let mut quiet = Moment::at(0);
    let mut settled = None;
    let late = loop {
        while let Some((_, one)) =
            due.next_if(|(at, _)| Moment::at(0).after(Duration::from_secs(*at)) <= stage.world.now)
        {
            act(&mut stage, *one);
            quiet = stage.world.now;
        }
        let next = due.peek().map(|(at, _)| Moment::at(0).after(Duration::from_secs(*at)));
        stage.world.pace.tick = next.map_or(LONGEST_TICK, |at| at.since(stage.world.now).min(LONGEST_TICK));
        stage.world.tick();
        stage.stays.look(&stage.world);
        watch.look(&stage);
        if waits_for_a_stay(&stage) {
            quiet = stage.world.now;
        }
        if next.is_some() {
            continue;
        }
        if finished(&stage) {
            let since = *settled.get_or_insert(stage.world.now);
            if stage.world.now.since(since) >= SETTLE {
                break None;
            }
        } else if stage.world.now.since(quiet) > bounds(&stage, &given).work {
            break Some(stage.world.now.since(quiet));
        }
    };
    outcome_of(stage, given, late, watch.faults)
}
