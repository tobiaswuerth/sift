use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, at_work};
use sift_agent::watching::LONGEST_CALL;
use sift_core::time::Moment;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder, WorkerSign};
use sift_testkit::seeded::Seeded;

use crate::rig::{
    CARD, Lane, Rig, answer, answered, call, called, card_and_processor, crops, end, joined_with, loaded, order,
    package, rows, tariff, worker,
};

const TURN: Duration = Duration::from_millis(40);
const COMPILE: Duration = Duration::from_secs(6);
const SEARCH: Duration = Duration::from_millis(5);
const SEARCHED_EVERY: Duration = Duration::from_millis(250);
const SEARCHES: u64 = 400;
const NEW_SHAPE_IN: u64 = 20;
const FIRST_SEARCH: u64 = 1_000;
const ASIDE: WorkerNews = WorkerNews::Aside { model: 1 };
const BACK: WorkerNews = WorkerNews::Back;
const TURNED: WorkerNews = WorkerNews::Turned { model: 1, micros: 100, waits: true };

fn reader() -> WorkerKey {
    worker(ModelKind::Reading, CARD)
}

fn embedder() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn turn() -> AgentEffect {
    order(reader(), WorkerOrder::Turn { model: 1 })
}

fn reading_in_turn() -> Rig {
    let (reading, text) = (package(1, ModelKind::Reading), package(2, ModelKind::Embedding));
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &reading);
    rig.uses(1, 8, &text);
    rig.sought(1, &[7, 8]);
    rig.news(reader(), loaded(1, &reading));
    rig.news(embedder(), loaded(2, &text));
    rig.ask(1, call(100, 7, Lane::Bulk, crops()));
    assert_eq!(rig.news(reader(), WorkerNews::Waits { model: 1 }), [turn()]);
    rig
}

#[test]
fn a_search_passes_a_turn_that_stands_aside_and_the_turn_holds_the_device_again_once_it_is_back() {
    let mut rig = reading_in_turn();
    assert_eq!(rig.ask(1, call(200, 8, Lane::Search, rows())), []);
    assert_eq!(rig.news(reader(), ASIDE), [called(embedder(), 2, 2, Lane::Search, rows())]);
    assert_eq!(rig.news(embedder(), answer(2)), [answered(1, 200)]);
    assert_eq!(rig.news(reader(), BACK), []);
    assert_eq!(rig.ask(1, call(201, 8, Lane::Search, rows())), []);
    assert_eq!(rig.news(reader(), TURNED), [called(embedder(), 3, 2, Lane::Search, rows())]);
    assert_eq!(rig.news(embedder(), answer(3)), [answered(1, 201), turn()]);
}

#[test]
fn a_turn_that_comes_back_to_a_device_in_use_ends_beside_it_and_lets_go_of_nothing_but_itself() {
    let mut rig = reading_in_turn();
    rig.news(reader(), ASIDE);
    assert_eq!(rig.ask(1, call(200, 8, Lane::Bulk, rows())), [called(embedder(), 2, 2, Lane::Bulk, rows())]);
    assert_eq!(rig.news(reader(), BACK), []);
    assert_eq!(rig.news(reader(), TURNED), []);
    assert_eq!(rig.ask(1, call(201, 8, Lane::Search, rows())), []);
    assert_eq!(rig.news(embedder(), answer(2)), [answered(1, 200), called(embedder(), 3, 2, Lane::Search, rows())]);
    assert_eq!(rig.news(embedder(), answer(3)), [answered(1, 201), turn()]);
}

#[test]
fn a_turn_that_comes_back_to_a_device_in_use_leaves_it_to_the_others_until_it_is_over() {
    let mut rig = reading_in_turn();
    rig.news(reader(), ASIDE);
    rig.ask(1, call(200, 8, Lane::Bulk, rows()));
    rig.ask(1, call(201, 8, Lane::Bulk, rows()));
    assert_eq!(rig.news(reader(), BACK), []);
    assert_eq!(rig.news(embedder(), answer(2)), [answered(1, 200), called(embedder(), 3, 2, Lane::Bulk, rows())]);
}

#[test]
fn a_call_that_stands_aside_holds_back_its_own_worker_alone() {
    let mut rig = reading_in_turn();
    rig.news(reader(), TURNED);
    rig.news(reader(), WorkerNews::Turned { model: 1, micros: 100, waits: false });
    assert_eq!(rig.ask(1, call(200, 8, Lane::Bulk, rows())), [called(embedder(), 2, 2, Lane::Bulk, rows())]);
    rig.ask(1, call(201, 8, Lane::Bulk, rows()));
    rig.ask(1, call(202, 8, Lane::Search, rows()));
    assert_eq!(rig.news(reader(), WorkerNews::Waits { model: 1 }), []);
    assert_eq!(rig.news(embedder(), WorkerNews::Aside { model: 2 }), [turn()]);
    assert_eq!(rig.news(embedder(), BACK), []);
    assert_eq!(rig.news(embedder(), answer(2)), [answered(1, 200)]);
    assert_eq!(rig.news(reader(), TURNED), [called(embedder(), 3, 2, Lane::Search, rows())]);
}

#[test]
fn a_worker_that_says_it_stands_aside_without_a_turn_changes_nothing() {
    let mut rig = reading_in_turn();
    rig.ask(1, call(200, 8, Lane::Search, rows()));
    for news in [WorkerNews::Aside { model: 2 }, BACK] {
        assert_eq!(rig.news(embedder(), news), []);
    }
    for news in [WorkerNews::Aside { model: 9 }, BACK] {
        assert_eq!(rig.news(reader(), news), []);
    }
    assert_eq!(rig.news(reader(), TURNED), [called(embedder(), 2, 2, Lane::Search, rows())]);
}

#[test]
fn an_agent_whose_one_turn_stands_aside_is_at_work_until_the_turn_is_over() {
    let mut rig = reading_in_turn();
    assert!(at_work(&rig.machine));
    rig.news(reader(), ASIDE);
    assert!(at_work(&rig.machine));
    rig.news(reader(), WorkerNews::Turned { model: 1, micros: 100, waits: false });
    assert!(!at_work(&rig.machine));
}

#[test]
fn a_worker_without_a_call_is_not_ended_as_silent_while_another_works_on_its_device() {
    let mut rig = reading_in_turn();
    for _ in 0..15 {
        rig.pass(Duration::from_secs(1));
        rig.news(reader(), WorkerNews::Sign(WorkerSign::default()));
        assert!(!rig.tick().contains(&end(embedder())));
    }
}

#[test]
fn a_worker_that_stands_aside_is_still_at_work_and_its_turn_may_take_no_longer_than_any() {
    let mut silent = reading_in_turn();
    silent.news(reader(), ASIDE);
    silent.pass(Duration::from_secs(11));
    assert!(silent.tick().contains(&end(reader())));
    let mut busy = reading_in_turn();
    busy.news(reader(), ASIDE);
    let seconds = LONGEST_CALL.as_secs();
    for _ in 0..seconds {
        busy.news(reader(), WorkerNews::Sign(WorkerSign::default()));
        assert!(!busy.tick().contains(&end(reader())));
        busy.pass(Duration::from_secs(1));
    }
    busy.news(reader(), WorkerNews::Sign(WorkerSign::default()));
    busy.pass(Duration::from_nanos(1));
    assert!(busy.tick().contains(&end(reader())));
}

#[derive(Clone, Copy)]
enum CardDoes {
    Asks,
    ComesBack,
    Turns,
    Answers(u64),
}

struct CompilingCard {
    rig: Rig,
    seeded: Seeded,
    events: Vec<(Moment, CardDoes)>,
    asked: Vec<Moment>,
    waited: Vec<Duration>,
    compiled: u32,
}

impl CompilingCard {
    fn new(seed: u64) -> Self {
        let rig = reading_in_turn();
        let now = rig.now;
        let events = vec![(now.after(TURN), CardDoes::Turns), (now, CardDoes::Asks)];
        Self { rig, seeded: Seeded::new(seed), events, asked: Vec::new(), waited: Vec::new(), compiled: 0 }
    }

    fn later(&mut self, after: Duration, does: CardDoes) {
        self.events.push((self.rig.now.after(after), does));
    }

    fn hear(&mut self, effects: &[AgentEffect]) {
        for effect in effects {
            match effect {
                AgentEffect::Order { order: WorkerOrder::Turn { .. }, .. } if self.seeded.below(NEW_SHAPE_IN) == 0 => {
                    self.compiled = self.compiled.saturating_add(1);
                    self.later(COMPILE, CardDoes::ComesBack);
                    let passed = self.rig.news(reader(), ASIDE);
                    self.hear(&passed);
                }
                AgentEffect::Order { order: WorkerOrder::Turn { .. }, .. } => self.later(TURN, CardDoes::Turns),
                AgentEffect::Order { order: WorkerOrder::Call(call), .. } => {
                    self.later(SEARCH, CardDoes::Answers(call.head.id));
                }
                AgentEffect::Tell { told: sift_proto::agent::AgentTold::Answer(answer), .. } => {
                    let place = usize::try_from(answer.id.saturating_sub(FIRST_SEARCH)).unwrap_or(0);
                    let since = self.asked.get(place).copied().unwrap_or(self.rig.now);
                    self.waited.push(self.rig.now.since(since));
                }
                AgentEffect::Order { .. }
                | AgentEffect::Tell { .. }
                | AgentEffect::Open { .. }
                | AgentEffect::Start { .. }
                | AgentEffect::End { .. }
                | AgentEffect::Part { .. }
                | AgentEffect::Close => {}
            }
        }
    }

    fn next(&mut self) {
        let first = self.events.iter().enumerate().min_by_key(|(place, (at, _))| (*at, *place)).map(|(place, _)| place);
        let Some((at, does)) = first.map(|place| self.events.remove(place)) else { return };
        self.rig.now = at;
        let effects = match does {
            CardDoes::Asks => {
                let id = FIRST_SEARCH.saturating_add(u64::try_from(self.asked.len()).unwrap_or(0));
                self.asked.push(at);
                self.later(SEARCHED_EVERY, CardDoes::Asks);
                self.rig.ask(1, call(id, 8, Lane::Search, rows()))
            }
            CardDoes::ComesBack => {
                self.later(TURN, CardDoes::Turns);
                self.rig.news(reader(), BACK)
            }
            CardDoes::Turns => self.rig.news(reader(), TURNED),
            CardDoes::Answers(id) => self.rig.news(embedder(), answer(id)),
        };
        self.hear(&effects);
    }
}

#[test]
fn no_search_waits_longer_than_one_turn_beside_a_model_that_compiles_for_seconds_at_each_shape_it_meets() {
    let mut card = CompilingCard::new(1);
    while u64::try_from(card.waited.len()).unwrap_or(u64::MAX) < SEARCHES && card.events.len() < 100 {
        card.next();
    }
    assert!(card.compiled > 5, "{} shapes were compiled", card.compiled);
    assert_eq!(card.waited.iter().max().copied().map(|most| most <= TURN.saturating_add(SEARCH)), Some(true));
}
