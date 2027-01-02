use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_core::time::Moment;
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt, WorkWaits};
use sift_proto::calls::{CallHead, CallWork};
use sift_proto::worker::{ModelFacts, ModelKind, WorkerNews, WorkerOrder};
use sift_testkit::seeded::Seeded;

use crate::rig::{
    CARD, Lane, Rig, answer, answered, call, called, card_and_processor, crops, facts, joined_with, order, package,
    rows, tariff, worker,
};

const ASIDE: WorkerNews = WorkerNews::Aside { model: 1 };
const BACK: WorkerNews = WorkerNews::Back;
const NOTHING: [u64; 0] = [];
const COMPILE: Duration = Duration::from_secs(3);
const BULK: Duration = Duration::from_millis(9);
const SEARCH: Duration = Duration::from_millis(2);
const SEARCHED_EVERY: Duration = Duration::from_millis(50);
const SEARCHES: usize = 3_000;
const SHAPES: u64 = 40;
const FIRST_SEARCH: u64 = 1 << 20;

fn rowed() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn apart(model: u32, package: &PackageAt) -> WorkerNews {
    WorkerNews::Loaded { model, facts: ModelFacts { apart: true, ..facts(package) }, micros: 5 }
}

fn calls_to(at: WorkerKey, effects: &[AgentEffect]) -> Vec<u64> {
    let call = |effect: &AgentEffect| {
        let AgentEffect::Order { worker, order: WorkerOrder::Call(call) } = effect else { return None };
        (*worker == at).then_some(call.head.id)
    };
    effects.iter().filter_map(call).collect()
}

fn searched() -> Rig {
    let (text, ranker) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &ranker);
    rig.sought(1, &[7, 8]);
    rig.news(rowed(), apart(1, &text));
    rig.news(rowed(), apart(2, &ranker));
    rig
}

#[test]
fn a_worker_gets_two_bulk_calls_of_a_model_with_a_session_for_searches_and_one_search_beside_them() {
    let mut rig = searched();
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), [called(rowed(), 1, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), [called(rowed(), 2, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(102, 7, Lane::Bulk, rows())), []);
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), [called(rowed(), 3, 1, Lane::Search, rows())]);
    assert_eq!(rig.ask(1, call(201, 8, Lane::Search, rows())), []);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(1, 100)]);
    let next =
        [answered(1, 200), called(rowed(), 4, 2, Lane::Search, rows()), called(rowed(), 5, 1, Lane::Bulk, rows())];
    assert_eq!(rig.news(rowed(), answer(3)), next);
}

#[test]
fn a_search_passes_bulk_calls_that_stand_aside_and_no_further_bulk_call_follows_until_they_are_back() {
    let mut rig = searched();
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    assert_eq!(rig.news(rowed(), ASIDE), []);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), []);
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), [called(rowed(), 2, 1, Lane::Search, rows())]);
    assert_eq!(rig.news(rowed(), answer(2)), [answered(1, 200)]);
    assert_eq!(rig.news(rowed(), BACK), [called(rowed(), 3, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(1, 100)]);
}

#[test]
fn a_call_that_a_lost_worker_held_runs_alone_on_the_next_one() {
    let mut rig = searched();
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.feed(AgentEvent::Ended { worker: rowed(), why: "it crashed".to_owned() });
    let text = package(1, ModelKind::Embedding);
    let sent = |effects: &[AgentEffect]| calls_to(rowed(), effects);
    assert_eq!(sent(&rig.news(rowed(), apart(1, &text))), [3]);
    assert_eq!(sent(&rig.ask(1, call(102, 7, Lane::Bulk, rows()))), NOTHING);
    assert_eq!(sent(&rig.ask(1, call(200, 7, Lane::Search, rows()))), NOTHING);
    assert_eq!(sent(&rig.news(rowed(), answer(3))), [4]);
    assert_eq!(sent(&rig.news(rowed(), answer(4))), [5]);
    assert_eq!(sent(&rig.news(rowed(), answer(5))), [6]);
}

#[test]
fn a_search_passes_a_call_that_runs_alone_once_that_stands_aside() {
    let mut rig = searched();
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.feed(AgentEvent::Ended { worker: rowed(), why: "it crashed".to_owned() });
    rig.news(rowed(), apart(1, &package(1, ModelKind::Embedding)));
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), []);
    assert_eq!(calls_to(rowed(), &rig.news(rowed(), ASIDE)), [4]);
}

#[test]
fn calls_that_stand_aside_leave_the_device_to_the_turn_of_another_worker() {
    let (text, reading) = (package(1, ModelKind::Embedding), package(2, ModelKind::Reading));
    let reader = worker(ModelKind::Reading, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &reading);
    rig.sought(1, &[7, 8]);
    rig.news(rowed(), apart(1, &text));
    rig.news(reader, crate::rig::loaded(2, &reading));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), [called(rowed(), 2, 1, Lane::Bulk, rows())]);
    rig.ask(1, call(300, 8, Lane::Bulk, crops()));
    assert_eq!(rig.news(reader, WorkerNews::Waits { model: 2 }), []);
    assert_eq!(rig.news(rowed(), ASIDE), [order(reader, WorkerOrder::Turn { model: 2 })]);
}

#[test]
fn a_call_that_goes_alone_waits_for_the_search_in_hand_and_no_other_call_passes_it() {
    let (text, ranker) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &ranker);
    rig.sought(1, &[7, 8]);
    rig.news(rowed(), apart(1, &text));
    rig.news(rowed(), crate::rig::loaded(2, &ranker));
    rig.ask(1, call(200, 7, Lane::Search, rows()));
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, rows())), []);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(1, 200), called(rowed(), 2, 2, Lane::Bulk, rows())]);
    assert_eq!(rig.news(rowed(), answer(2)), [answered(1, 100)]);
    assert_eq!(rig.ask(1, call(300, 7, Lane::Bulk, rows())), [called(rowed(), 3, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(101, 8, Lane::Bulk, rows())), []);
    rig.ask(1, EngineAsk::Waits(WorkWaits { model: 8, units: 10, worth: 1e9, head: 1e9, waited_ms: 0 }));
    assert_eq!(rig.ask(1, call(301, 7, Lane::Bulk, rows())), []);
    assert_eq!(rig.news(rowed(), answer(3)), [answered(1, 300), called(rowed(), 4, 2, Lane::Bulk, rows())]);
}

#[test]
fn a_search_waits_for_a_call_that_stands_aside_where_its_model_has_one_session_for_all() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.sought(1, &[7]);
    rig.news(rowed(), crate::rig::loaded(1, &text));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(200, 7, Lane::Search, rows()));
    assert_eq!(rig.news(rowed(), ASIDE), []);
    assert_eq!(rig.news(rowed(), BACK), []);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(1, 100), called(rowed(), 2, 1, Lane::Search, rows())]);
}

fn beside_a_ranker_of_one_session() -> Rig {
    let (ranker, text) = (package(1, ModelKind::Ranking), package(2, ModelKind::Embedding));
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &ranker);
    rig.uses(1, 8, &text);
    rig.sought(1, &[7, 8]);
    rig.news(rowed(), apart(2, &text));
    rig
}

#[test]
fn a_search_that_can_run_does_not_wait_behind_one_that_cannot() {
    let mut rig = beside_a_ranker_of_one_session();
    rig.news(rowed(), crate::rig::loaded(1, &package(1, ModelKind::Ranking)));
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, rows())), [called(rowed(), 1, 2, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), []);
    assert_eq!(rig.ask(1, call(201, 8, Lane::Search, rows())), [called(rowed(), 2, 2, Lane::Search, rows())]);
    assert_eq!(rig.ask(1, call(101, 8, Lane::Bulk, rows())), []);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(1, 100)]);
    assert_eq!(rig.news(rowed(), answer(2)), [answered(1, 201), called(rowed(), 3, 1, Lane::Search, rows())]);
    assert_eq!(calls_to(rowed(), &rig.news(rowed(), answer(3))), [4]);
    rig.news(rowed(), answer(4));
    assert_eq!(rig.ask(1, call(202, 8, Lane::Search, rows())), [called(rowed(), 5, 2, Lane::Search, rows())]);
    assert_eq!(rig.ask(1, call(102, 8, Lane::Bulk, rows())), [called(rowed(), 6, 2, Lane::Bulk, rows())]);
}

#[test]
fn no_bulk_call_passes_a_worthier_one_that_has_to_run_alone() {
    let mut rig = searched();
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.feed(AgentEvent::Ended { worker: rowed(), why: "it crashed".to_owned() });
    let sent = |effects: &[AgentEffect]| calls_to(rowed(), effects);
    rig.news(rowed(), apart(2, &package(2, ModelKind::Ranking)));
    assert_eq!(sent(&rig.ask(1, call(300, 8, Lane::Bulk, rows()))), [3]);
    rig.ask(1, EngineAsk::Waits(WorkWaits { model: 7, units: 10, worth: 1e9, head: 1e9, waited_ms: 0 }));
    assert_eq!(sent(&rig.news(rowed(), apart(1, &package(1, ModelKind::Embedding)))), NOTHING);
    assert_eq!(sent(&rig.ask(1, call(301, 8, Lane::Bulk, rows()))), NOTHING);
    assert_eq!(sent(&rig.news(rowed(), answer(3))), [4]);
}

#[test]
fn bulk_calls_are_handed_one_at_a_time_while_a_model_of_one_session_loads_or_lies_on_the_card() {
    let mut rig = beside_a_ranker_of_one_session();
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, rows())), [called(rowed(), 1, 2, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(101, 8, Lane::Bulk, rows())), []);
    assert_eq!(calls_to(rowed(), &rig.news(rowed(), crate::rig::loaded(1, &package(1, ModelKind::Ranking)))), NOTHING);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(1, 100), called(rowed(), 2, 2, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(102, 8, Lane::Bulk, rows())), []);
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), []);
    assert_eq!(rig.news(rowed(), answer(2)), [answered(1, 101), called(rowed(), 3, 1, Lane::Search, rows())]);
}

#[test]
fn a_search_that_a_lost_worker_held_runs_alone_on_the_next_one() {
    let mut rig = searched();
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(200, 7, Lane::Search, rows()));
    rig.feed(AgentEvent::Ended { worker: rowed(), why: "it crashed".to_owned() });
    let sent = |effects: &[AgentEffect]| calls_to(rowed(), effects);
    assert_eq!(sent(&rig.news(rowed(), apart(1, &package(1, ModelKind::Embedding)))), [3]);
    assert_eq!(sent(&rig.news(rowed(), apart(2, &package(2, ModelKind::Ranking)))), NOTHING);
    rig.ask(1, EngineAsk::Waits(WorkWaits { model: 8, units: 10, worth: 1e9, head: 1e9, waited_ms: 0 }));
    assert_eq!(sent(&rig.ask(1, call(300, 8, Lane::Bulk, rows()))), NOTHING);
    assert_eq!(sent(&rig.ask(1, call(201, 8, Lane::Search, rows()))), NOTHING);
    let over = rig.news(rowed(), answer(3));
    assert_eq!((over.first(), sent(&over)), (Some(&answered(1, 200)), vec![4, 5]));
}

#[test]
fn a_form_that_takes_fewer_rows_than_a_call_holds_is_told_before_that_call_is_answered_as_crowded() {
    let ranker = package(1, ModelKind::Ranking);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &ranker);
    rig.sought(1, &[7]);
    let whole = ModelFacts { most_rows: 65_536, apart: true, ..facts(&ranker) };
    rig.news(rowed(), WorkerNews::Loaded { model: 1, facts: whole, micros: 5 });
    rig.news(rowed(), WorkerNews::Unloaded { model: 1 });
    let pairs = CallWork::Rank { pairs: vec![vec![1, 2]; 100] };
    rig.ask(1, call(200, 7, Lane::Search, pairs));
    let fewer = ModelFacts { most_rows: 20, ..facts(&ranker) };
    let effects = rig.news(rowed(), WorkerNews::Loaded { model: 1, facts: fewer, micros: 5 });
    let place = |found: fn(&AgentTold) -> bool| {
        effects.iter().position(|effect| matches!(effect, AgentEffect::Tell { told, .. } if found(told)))
    };
    let facts_at = place(|told| matches!(told, AgentTold::Facts { facts, .. } if facts.most_rows == 20));
    let crowded_at = place(|told| *told == AgentTold::Crowded { call: 200 });
    assert!(facts_at.is_some() && facts_at < crowded_at, "{effects:?}");
}

#[derive(Clone, Copy)]
enum Does {
    Asks,
    ComesBack,
    Answers { call: u64, search: bool },
}

struct SlowAtFirst {
    rig: Rig,
    seeded: Seeded,
    events: Vec<(Moment, Does)>,
    standing: VecDeque<u64>,
    met: BTreeSet<u64>,
    asked: Vec<Moment>,
    waited: Vec<Duration>,
    bulk: u64,
}

impl SlowAtFirst {
    fn new(seed: u64) -> Self {
        let rig = searched();
        let events = vec![(rig.now, Does::Asks)];
        let (standing, met) = (VecDeque::new(), BTreeSet::new());
        let (asked, waited) = (Vec::new(), Vec::new());
        let mut card = Self { rig, seeded: Seeded::new(seed), events, standing, met, asked, waited, bulk: 0 };
        (0..2).for_each(|_| card.feed());
        card
    }

    fn later(&mut self, after: Duration, does: Does) {
        self.events.push((self.rig.now.after(after), does));
    }

    fn feed(&mut self) {
        self.bulk = self.bulk.saturating_add(1);
        let effects = self.rig.ask(1, call(self.bulk, 7, Lane::Bulk, rows()));
        self.hear(&effects);
    }

    fn begin(&mut self) {
        let Some(call) = self.standing.front().copied() else { return };
        if self.met.insert(self.seeded.below(SHAPES)) {
            self.later(COMPILE, Does::ComesBack);
            let passed = self.rig.news(rowed(), ASIDE);
            self.hear(&passed);
        } else {
            self.later(BULK, Does::Answers { call, search: false });
        }
    }

    fn take(&mut self, head: CallHead) {
        let CallHead { id: call, search, .. } = head;
        if search {
            return self.later(SEARCH, Does::Answers { call, search });
        }
        self.standing.push_back(call);
        if self.standing.len() == 1 {
            self.begin();
        }
    }

    fn hear(&mut self, effects: &[AgentEffect]) {
        for effect in effects {
            if let AgentEffect::Order { order: WorkerOrder::Call(call), .. } = effect {
                self.take(call.head);
            }
            let AgentEffect::Tell { told: AgentTold::Answer(answer), .. } = effect else { continue };
            match answer.id.checked_sub(FIRST_SEARCH).and_then(|place| self.asked.get(usize::try_from(place).ok()?)) {
                Some(since) => self.waited.push(self.rig.now.since(*since)),
                None => self.feed(),
            }
        }
    }

    fn search(&mut self) -> Vec<AgentEffect> {
        let id = FIRST_SEARCH.saturating_add(u64::try_from(self.asked.len()).unwrap_or(0));
        self.asked.push(self.rig.now);
        self.later(SEARCHED_EVERY, Does::Asks);
        self.rig.ask(1, call(id, 7, Lane::Search, rows()))
    }

    fn next(&mut self) {
        let first = self.events.iter().enumerate().min_by_key(|(place, (at, _))| (*at, *place)).map(|(place, _)| place);
        let Some((at, does)) = first.map(|place| self.events.remove(place)) else { return };
        self.rig.now = at;
        let effects = match does {
            Does::Asks => self.search(),
            Does::ComesBack => {
                let call = self.standing.front().copied().unwrap_or(0);
                self.later(BULK, Does::Answers { call, search: false });
                self.rig.news(rowed(), BACK)
            }
            Does::Answers { call, search } => {
                let effects = self.rig.news(rowed(), answer(call));
                if !search {
                    self.standing.pop_front();
                    self.begin();
                }
                effects
            }
        };
        self.hear(&effects);
    }
}

#[test]
fn no_search_waits_for_a_bulk_call_however_slow_it_is_the_first_time_at_each_shape() {
    for seed in 0..5 {
        let mut card = SlowAtFirst::new(seed);
        while card.waited.len() < SEARCHES {
            card.next();
        }
        assert_eq!(card.waited.iter().max(), Some(&SEARCH), "seed {seed}");
        assert!(card.met.len() > 5 && card.bulk > 100, "seed {seed}: {} shapes, {} calls", card.met.len(), card.bulk);
    }
}
