use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::Hosting;
use sift_plan::prices::{Price, Prices};
use sift_plan::stay::{FIRST_STAY, SearchGaps};
use sift_testkit::seeded::Seeded;

use crate::chain::{CALL, LONGEST, PAGES, PageChain};
use crate::world::{Truth, World, group_of, offer};
use crate::{DESCRIBING, GB, PAGE, READING, TEXT, card, on, tenths};

const SEARCHED: Hosting = on(TEXT, card(0));
const SEEDS: u64 = 12;
const PAUSES: [u64; 4] = [250, 1_000, 5_000, 30_000];
const ALONE: Duration = Duration::from_secs(10);
const BUDGET: u64 = 216;

const EXACT: u64 = 100;

struct Sizes {
    card: u64,
    searched: u64,
    layout: u64,
    decoders: [u64; 2],
    told: u64,
}

fn each_decoder_fits_beside_the_searched_model(seeded: &mut Seeded) -> Sizes {
    let searched = seeded.below(50).saturating_add(10);
    let half = BUDGET.saturating_sub(searched) / 2;
    let decoders = [(); 2].map(|()| seeded.below(half).saturating_add(half).saturating_add(1));
    Sizes { card: 24, searched, layout: seeded.below(30).saturating_add(10), decoders, told: EXACT }
}

fn told_at(percent: u64, hosting: Hosting, world: &mut World, truth: Truth) {
    let bytes = (truth.bytes / EXACT).saturating_mul(percent);
    let sizes = vec![Price { size: truth.size, bytes, each: truth.a_second.recip(), built: true }];
    let (group, searched) = (group_of(hosting.model), hosting == SEARCHED);
    let prices = Prices { group, searched, sizes, load: truth.load, build: Duration::ZERO };
    offer(world, hosting, vec![truth], prices);
}

fn sized(seed: u64, sizes: &Sizes) -> World {
    let [reading, describing] = sizes.decoders;
    let truth =
        |size, bytes, a_second, load| Truth { size, bytes: tenths(bytes), a_second, load: Duration::from_millis(load) };
    let mut world = World::new(seed).device(card(0), sizes.card.saturating_mul(GB));
    told_at(EXACT, SEARCHED, &mut world, truth(32, sizes.searched, 377_000.0, 900));
    told_at(sizes.told, on(PAGE, card(0)), &mut world, truth(8, sizes.layout, 15.0, 1_000));
    told_at(sizes.told, on(READING, card(0)), &mut world, truth(8, reading, 12.0, 4_000));
    told_at(sizes.told, on(DESCRIBING, card(0)), &mut world, truth(2, describing, 2.0, 4_500));
    (world.pace.call, world.pace.jitter) = (CALL, 40);
    world
}

#[derive(Clone, Copy)]
struct Others {
    least: u64,
    swing: u64,
    steps: u64,
}

const NO_OTHERS: Others = Others { least: 0, swing: 1, steps: u64::MAX };

struct SearchedChain {
    chain: PageChain,
    others: Others,
    moved: Seeded,
    steps: u64,
    gaps: SearchGaps,
    pause: Duration,
    due: Moment,
    cold: Vec<Moment>,
}

impl SearchedChain {
    fn searched_alone(sizes: &Sizes, seed: u64, pause: u64) -> Self {
        let chain = PageChain::over(sized(seed, sizes), seed);
        let pause = Duration::from_millis(pause);
        let (gaps, due, others, moved) = (SearchGaps::default(), Moment::at(0), NO_OTHERS, Seeded::new(seed));
        let mut searched = Self { chain, others, moved, steps: 0, gaps, pause, due, cold: Vec::new() };
        searched.run(ALONE);
        searched.cold.clear();
        searched
    }

    fn search(&mut self) {
        let world = &mut self.chain.world;
        let unanswered = world.asked.get(&TEXT).is_some_and(|asked| !asked.is_empty());
        if unanswered || world.now < self.due {
            return;
        }
        if !world.ready.contains_key(&SEARCHED) {
            self.cold.push(world.now);
        }
        self.gaps.mark(world.now);
        world.search(TEXT, self.gaps.stay());
        self.due = world.now.after(self.pause);
    }

    fn step(&mut self) {
        let Others { least, swing, steps } = self.others;
        if self.steps.is_multiple_of(steps) {
            self.chain.world.others(card(0), tenths(least.saturating_add(self.moved.below(swing))));
        }
        self.steps = self.steps.saturating_add(1);
        self.search();
        self.chain.world.tick();
        self.chain.read_on();
    }

    fn run(&mut self, span: Duration) {
        let until = self.chain.world.now.after(span);
        while self.chain.world.now < until {
            self.step();
        }
    }

    fn read_pages(&mut self) -> bool {
        let until = self.chain.world.now.after(LONGEST);
        while !self.chain.ended() && self.chain.world.now < until {
            self.step();
        }
        self.chain.ended()
    }

    fn loads(&self) -> usize {
        self.chain.world.told.loads.iter().filter(|hosting| **hosting == SEARCHED).count()
    }

    fn pages(&self) -> u64 {
        self.chain.world.told.done.get(&PAGE).copied().unwrap_or(0)
    }

    fn told(&mut self) -> (bool, u64, usize, usize) {
        self.chain.world.work(PAGE, PAGES, 1.0);
        (self.read_pages(), self.pages(), self.loads(), self.cold.len())
    }
}

#[test]
fn a_search_beside_a_stream_of_pages_waits_for_no_load_where_each_page_model_fits_beside_its_model() {
    let mut wrong = Vec::new();
    for seed in 1..=SEEDS {
        let sizes = each_decoder_fits_beside_the_searched_model(&mut Seeded::new(seed));
        for pause in PAUSES {
            let mut searched = SearchedChain::searched_alone(&sizes, seed, pause);
            let told = searched.told();
            if told != (true, PAGES, 1, 0) {
                wrong.push(format!("seed {seed}, a search every {pause} ms: {told:?}"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

const TOO_SMALL: Sizes = Sizes { card: 8, searched: 17, layout: 22, decoders: [60, 62], told: EXACT };

#[test]
fn page_models_that_never_fit_beside_the_model_of_searches_wait_until_its_stay_after_the_last_search_is_over() {
    for pause in PAUSES {
        let mut searched = SearchedChain::searched_alone(&TOO_SMALL, 1, pause);
        searched.chain.world.work(PAGE, PAGES, 1.0);
        searched.run(Duration::from_mins(1));
        assert_eq!((searched.pages(), searched.loads(), searched.cold.len()), (PAGES, 1, 0), "every {pause} ms");
        searched.pause = Duration::from_hours(1);
        let waiting = searched.chain.world.waiting(READING);
        searched.run(FIRST_STAY);
        assert_eq!((searched.chain.world.waiting(READING), waiting > 0), (waiting, true), "every {pause} ms");
        searched.run(Duration::from_mins(1));
        assert_eq!((searched.read_pages(), searched.cold.len()), (true, 0), "every {pause} ms");
    }
}

const NEARLY_FILLED: Sizes = Sizes { card: 24, searched: 60, layout: 34, decoders: [84, 90], told: EXACT };
const NEWS_LATE: [u64; 4] = [0, 40, 400, 1_500];
const CHURNS: u64 = 4;
const MOVES: [u64; 6] = [1, 3, 10, 30, 100, 600];

fn one_of<const MANY: usize>(seeded: &mut Seeded, from: [u64; MANY]) -> u64 {
    let place = usize::try_from(seeded.below(u64::try_from(MANY).unwrap_or(1))).unwrap_or(0);
    from.get(place).copied().unwrap_or(0)
}

#[test]
fn the_pages_are_read_though_searches_never_pause_and_other_programs_take_memory_and_give_it_back() {
    let mut wrong = Vec::new();
    for (seed, pause) in (1..=CHURNS).flat_map(|seed| PAUSES.map(|pause| (seed, pause))) {
        for late in NEWS_LATE {
            let mut searched = SearchedChain::searched_alone(&NEARLY_FILLED, seed, pause);
            searched.chain.world.pace.jitter = late;
            searched.others = Others { least: 10, swing: 44, steps: 10 };
            let told = searched.told();
            if told != (true, PAGES, 1, 0) {
                wrong.push(format!("seed {seed}, a search every {pause} ms, news {late} ms late: {told:?}"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

const MACHINES: u64 = 120;

struct Machine {
    sizes: Sizes,
    others: Others,
    late: u64,
}

fn that_holds_each_page_model_beside_the_searched_one(seeded: &mut Seeded) -> Machine {
    let others =
        Others { least: seeded.below(30), swing: seeded.below(40).saturating_add(1), steps: one_of(seeded, MOVES) };
    let searched = seeded.below(60).saturating_add(5);
    let room = BUDGET.saturating_sub(others.least.saturating_add(others.swing)).saturating_sub(searched);
    let layout = seeded.below(room.min(60)).saturating_add(1);
    let decoders = [(); 2].map(|()| {
        let least = if seeded.below(3) == 0 { room.saturating_sub(4) } else { 0 };
        seeded.below(room.saturating_sub(least)).saturating_add(least).saturating_add(1)
    });
    let told = seeded.below(26).saturating_add(75);
    Machine { sizes: Sizes { card: 24, searched, layout, decoders, told }, others, late: one_of(seeded, NEWS_LATE) }
}

#[test]
fn the_pages_are_read_though_searches_never_pause_on_every_card_that_holds_each_model_beside_the_searched_one() {
    let mut wrong = Vec::new();
    for seed in 1..=MACHINES {
        let Machine { sizes, others, late } =
            that_holds_each_page_model_beside_the_searched_one(&mut Seeded::new(seed));
        let mut searched = SearchedChain::searched_alone(&sizes, seed, 250);
        searched.chain.world.pace.jitter = late;
        searched.others = others;
        let told = searched.told();
        if told != (true, PAGES, 1, 0) {
            wrong.push(format!("seed {seed}: {told:?}"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}
