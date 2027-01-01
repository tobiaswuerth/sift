use std::time::Duration;

use sift_plan::hosting::{DeviceId, DevicePlace, ModelId};
use sift_testkit::seeded::Seeded;

use crate::world::{Interest, Truth, World, busy_on};
use crate::{DESCRIBING, GB, PAGE, READING, card, on, tenths};

const PROCESSOR: DeviceId = DeviceId { machine: 0, place: DevicePlace::Processor };
const CHAIN: [ModelId; 3] = [PAGE, READING, DESCRIBING];
const SEEDS: u64 = 10;
const STREAMS: u64 = 2;
pub(crate) const PAGES: u64 = 70;
pub(crate) const LONGEST: Duration = Duration::from_mins(5);
const OTHERS_MOVE: u64 = 10;
pub(crate) const CALL: u64 = 8;
const NEWS_LATE: u64 = 1_500;

const fn truth(size: u32, bytes: u64, a_second: f64, load: Duration) -> Truth {
    Truth { size, bytes: tenths(bytes), a_second, load }
}

pub(crate) struct PageChain {
    pub(crate) world: World,
    seeded: Seeded,
    others: u64,
    fed: u64,
}

impl PageChain {
    fn begun(seed: u64) -> Self {
        let seconds = Duration::from_secs;
        let mut world = World::new(seed)
            .device(card(0), 24 * GB)
            .device(PROCESSOR, 200 * GB)
            .hosting(on(PAGE, card(0)), truth(8, 33, 15.0, seconds(3)), Interest::Unsearched)
            .hosting(on(READING, card(0)), truth(8, 84, 12.0, seconds(5)), Interest::Unsearched)
            .hosting(on(DESCRIBING, card(0)), truth(2, 84, 2.0, seconds(5)), Interest::Unsearched)
            .hosting(on(PAGE, PROCESSOR), truth(8, 7, 0.5, seconds(2)), Interest::Unsearched)
            .hosting(on(READING, PROCESSOR), truth(8, 30, 0.05, seconds(4)), Interest::Unsearched)
            .hosting(on(DESCRIBING, PROCESSOR), truth(2, 30, 0.01, seconds(4)), Interest::Unsearched);
        (world.pace.call, world.pace.jitter) = (CALL, NEWS_LATE);
        Self::over(world, seed)
    }

    pub(crate) fn over(world: World, seed: u64) -> Self {
        let mut seeded = Seeded::new(seed);
        let others = seeded.below(20).saturating_add(5);
        Self { world, seeded, others, fed: 0 }
    }

    pub(crate) fn read_on(&mut self) {
        let done = self.world.told.done.get(&PAGE).copied().unwrap_or(0);
        while self.fed < done {
            self.fed = self.fed.saturating_add(1);
            self.world.work(READING, self.seeded.below(4).saturating_add(1), 1.0);
            if self.fed.is_multiple_of(2) {
                self.world.work(DESCRIBING, 1, 1.0);
            }
        }
    }

    pub(crate) fn ended(&self) -> bool {
        let waits = CHAIN.iter().any(|model| self.world.waiting(*model) > 0);
        !waits && [card(0), PROCESSOR].iter().all(|device| busy_on(&self.world, *device).is_none())
    }

    fn stream(&mut self) -> Duration {
        let began = self.world.now;
        self.world.work(PAGE, PAGES, 1.0);
        for tick in 0_u64.. {
            if tick.is_multiple_of(OTHERS_MOVE) {
                self.world.others(card(0), tenths(self.others.saturating_add(self.seeded.below(8))));
            }
            self.world.tick();
            self.read_on();
            if self.ended() || self.world.now.since(began) > LONGEST {
                break;
            }
        }
        self.world.now.since(began)
    }
}

fn on_the_processor(world: &World) -> Vec<ModelId> {
    world.told.loads.iter().filter(|hosting| hosting.device == PROCESSOR).map(|hosting| hosting.model).collect()
}

#[test]
fn no_model_of_a_chain_is_loaded_on_the_processor_while_the_card_can_take_it_once_it_has_settled() {
    let mut wrong = Vec::new();
    for seed in 1..=SEEDS {
        let mut chain = PageChain::begun(seed);
        let took: Vec<Duration> = (0..STREAMS).map(|_| chain.stream()).collect();
        let there = on_the_processor(&chain.world);
        let late = took.iter().any(|took| *took > LONGEST);
        if late || !there.is_empty() {
            wrong.push(format!("seed {seed}: {there:?}, {took:?}"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}
