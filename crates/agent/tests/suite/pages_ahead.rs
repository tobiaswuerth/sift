use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_agent::known::{DeviceRead, WorkerKey};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::AgentTold;
use sift_proto::calls::{AnswerWork, CallWork, ModelAnswer};
use sift_proto::page::Picture;
use sift_proto::worker::{ModelFacts, ModelKind, PictureWindow, WorkerNews, WorkerOrder};
use sift_testkit::seeded::Seeded;

use crate::rig::{
    CARD, GIB, Lane, Rig, SEATS, ahead, answer, answered, call, card_and_processor, crops, device, facts, joined_with,
    loaded, package, pictures, rows, start, tariff, worker,
};

pub(crate) const LAYOUT: u32 = 7;
const PIXEL: u64 = 3;

pub(crate) fn at_card(number: u32) -> WorkerKey {
    worker(ModelKind::Layout, DevicePlace::Card(number))
}

fn wide_page(pixels: u64) -> CallWork {
    let sides = [u32::try_from(pixels).unwrap_or(1), 1];
    let bytes = vec![0; usize::try_from(pixels.saturating_mul(PIXEL)).unwrap_or(0)];
    CallWork::Outline { pages: Picture::new(sides[0], sides[1], bytes).into_iter().collect(), lines: None }
}

pub(crate) fn page() -> CallWork {
    CallWork::Outline { pages: pictures(), lines: None }
}

pub(crate) fn outlining_on(devices: Vec<DeviceRead>, facts: impl Fn(ModelFacts) -> ModelFacts) -> Rig {
    let layout = package(1, ModelKind::Layout);
    let mut rig = joined_with(devices, tariff());
    rig.uses(1, LAYOUT, &layout);
    rig.sought(1, &[LAYOUT]);
    let told = facts(crate::rig::facts(&layout));
    rig.news(at_card(0), WorkerNews::Loaded { model: 1, facts: told, micros: 5 });
    rig
}

fn outlining() -> Rig {
    outlining_on(card_and_processor(), |facts| facts)
}

pub(crate) fn calls_in(effects: &[AgentEffect]) -> Vec<Handed> {
    let handed = |effect: &AgentEffect| {
        let AgentEffect::Order { worker, order: WorkerOrder::Call(call) } = effect else { return None };
        Some(Handed { worker: *worker, agent: call.head.id, bytes: call.work.picture_bytes() })
    };
    effects.iter().filter_map(handed).collect()
}

pub(crate) fn turns_in(effects: &[AgentEffect]) -> usize {
    effects.iter().filter(|effect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Turn { .. }, .. })).count()
}

pub(crate) fn settled_in(effects: &[AgentEffect]) -> Vec<u64> {
    let settled = |effect: &AgentEffect| {
        let AgentEffect::Tell { told, .. } = effect else { return None };
        if let AgentTold::Answer(answer) = told {
            return Some(answer.id);
        }
        if let AgentTold::Failed { call, .. } | AgentTold::Refused { call, .. } = told { Some(*call) } else { None }
    };
    effects.iter().filter_map(settled).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Handed {
    pub(crate) worker: WorkerKey,
    pub(crate) agent: u64,
    pub(crate) bytes: u64,
}

fn outlined_in(agent: u64, micros: u64) -> WorkerNews {
    WorkerNews::Answer(ModelAnswer { id: agent, micros, work: AnswerWork::Outlined { pages: vec![Vec::new()] } })
}

pub(crate) fn outlined(agent: u64) -> WorkerNews {
    outlined_in(agent, 10)
}

pub(crate) const LAST_TURN: WorkerNews = WorkerNews::Turned { model: 1, micros: 40_000, waits: false };
pub(crate) const TURN_WITH_MORE: WorkerNews = WorkerNews::Turned { model: 1, micros: 40_000, waits: true };

#[test]
fn pages_go_ahead_of_need_as_far_as_the_worker_told_and_the_next_as_one_is_answered() {
    let mut rig = outlining();
    let ahead = u64::from(SEATS) * 2;
    let sent: Vec<usize> =
        (0..ahead + 2).map(|id| calls_in(&rig.ask(1, call(100 + id, LAYOUT, Lane::Bulk, page()))).len()).collect();
    assert_eq!(sent, [1, 1, 1, 1, 1, 1, 1, 1, 0, 0]);
    let next = rig.news(at_card(0), outlined(1));
    assert_eq!((settled_in(&next), calls_in(&next).len()), (vec![100], 1));
}

struct Flood {
    rig: Rig,
    seeded: Seeded,
    held: BTreeMap<u64, u64>,
    settled: BTreeSet<u64>,
}

impl Flood {
    fn some_answer(&mut self) -> Vec<AgentEffect> {
        let place = usize::try_from(self.seeded.below(9)).unwrap_or(0);
        let Some(agent) = self.held.keys().nth(place).copied() else { return Vec::new() };
        self.held.remove(&agent);
        let refused = WorkerNews::Refused { call: agent, reason: "no".to_owned() };
        let news = if self.seeded.below(4) == 0 { refused } else { outlined(agent) };
        self.rig.news(at_card(0), news)
    }

    fn page(&mut self, id: u64) -> u64 {
        let mut effects =
            self.rig.ask(1, call(id, LAYOUT, Lane::Bulk, wide_page(self.seeded.below(60).saturating_add(1))));
        effects.extend(self.some_answer());
        self.held.extend(calls_in(&effects).into_iter().map(|one| (one.agent, one.bytes)));
        assert!(settled_in(&effects).into_iter().all(|page| self.settled.insert(page)), "a page was settled twice");
        self.held.values().sum()
    }
}

#[test]
fn the_pictures_in_a_worker_never_weigh_more_than_its_window_however_many_pages_come() {
    let window = 40 * PIXEL;
    let (mut filled, mut alone) = (0, 0);
    for seed in 0..40 {
        let rig = outlining_on(card_and_processor(), |facts| ModelFacts {
            window: PictureWindow { bytes: window, ..facts.window },
            ..facts
        });
        let seeded = Seeded::new(773 + seed);
        let mut flood = Flood { rig, seeded, held: BTreeMap::new(), settled: BTreeSet::new() };
        for id in 100..160 {
            let weight = flood.page(id);
            let count = flood.held.len();
            assert!(weight <= window || count == 1, "{weight} bytes in {count} pictures");
            filled += usize::from(count > 1);
            alone += usize::from(weight > window);
        }
    }
    assert!(filled > 100 && alone > 10, "{filled} times several, {alone} times one too heavy");
}

#[test]
fn a_search_goes_before_the_pages_that_wait_and_behind_one_turn_at_most() {
    let text = package(2, ModelKind::Embedding);
    let searching = worker(ModelKind::Embedding, CARD);
    let mut rig = outlining();
    rig.uses(1, 8, &text);
    rig.sought(1, &[8]);
    rig.news(searching, loaded(2, &text));
    for id in 100..104 {
        rig.ask(1, call(id, LAYOUT, Lane::Bulk, page()));
    }
    assert_eq!(turns_in(&rig.news(at_card(0), WorkerNews::Waits { model: 1 })), 1);
    assert_eq!(rig.ask(1, call(200, 8, Lane::Search, rows())), []);
    let next = rig.news(at_card(0), TURN_WITH_MORE);
    let handed: Vec<WorkerKey> = calls_in(&next).into_iter().map(|one| one.worker).collect();
    assert_eq!((handed, turns_in(&next)), (vec![searching], 0));
    let after = rig.news(searching, answer(5));
    assert_eq!((after.first(), turns_in(&after)), (Some(&answered(1, 200)), 1));
}

fn restarted(rig: &mut Rig, why: &str) -> Vec<AgentEffect> {
    let mut effects = rig.feed(AgentEvent::Ended { worker: at_card(0), why: why.to_owned() });
    if effects.contains(&start(at_card(0))) {
        effects.extend(rig.news(at_card(0), loaded(1, &package(1, ModelKind::Layout))));
    }
    effects
}

#[test]
fn after_a_worker_died_each_page_it_held_is_tried_alone_and_settled_once() {
    for killer in 100..106 {
        let mut rig = outlining();
        let mut effects: Vec<AgentEffect> =
            (100..106).flat_map(|id| rig.ask(1, call(id, LAYOUT, Lane::Bulk, page()))).collect();
        assert_eq!(calls_in(&effects).len(), 6);
        assert_eq!(turns_in(&rig.news(at_card(0), WorkerNews::Waits { model: 1 })), 1);
        effects = restarted(&mut rig, "it crashed");
        assert_eq!(settled_in(&effects), Vec::<u64>::new());
        let mut settled = Vec::new();
        for id in 100..106 {
            let sent: Vec<u64> = calls_in(&effects).into_iter().map(|one| one.agent).collect();
            assert_eq!(sent.len(), 1, "{effects:?}");
            assert_eq!(turns_in(&rig.news(at_card(0), WorkerNews::Waits { model: 1 })), 1);
            effects = if id == killer {
                restarted(&mut rig, "it crashed again")
            } else {
                let mut told = rig.news(at_card(0), outlined(sent.first().copied().unwrap_or(0)));
                told.extend(rig.news(at_card(0), LAST_TURN));
                told
            };
            settled.extend(settled_in(&effects));
            let reason = "it crashed again".to_owned();
            let blamed = AgentEffect::Tell { engine: 1, told: AgentTold::Failed { call: id, model: LAYOUT, reason } };
            assert_eq!(effects.contains(&blamed), id == killer);
        }
        assert_eq!(settled, (100..106).collect::<Vec<u64>>());
    }
}

#[test]
fn pages_flow_side_by_side_again_once_those_a_dead_worker_held_are_settled() {
    let mut rig = outlining();
    for id in 100..102 {
        rig.ask(1, call(id, LAYOUT, Lane::Bulk, page()));
    }
    let effects = restarted(&mut rig, "it crashed");
    assert_eq!(calls_in(&effects).len(), 1);
    for id in 102..105 {
        assert_eq!(calls_in(&rig.ask(1, call(id, LAYOUT, Lane::Bulk, page()))), []);
    }
    assert_eq!(calls_in(&rig.news(at_card(0), outlined(3))).len(), 1);
    assert_eq!(calls_in(&rig.news(at_card(0), outlined(4))).len(), 3);
}

#[test]
fn a_page_that_nobody_waits_for_any_more_is_not_tried_again_after_the_worker_died() {
    let mut rig = outlining();
    for id in 100..102 {
        rig.ask(1, call(id, LAYOUT, Lane::Bulk, page()));
    }
    rig.ask(1, sift_proto::asks::EngineAsk::Withdraw { id: 100 });
    let effects = restarted(&mut rig, "it crashed");
    assert_eq!(calls_in(&effects).len(), 1);
    let last = rig.news(at_card(0), outlined(3));
    assert_eq!((settled_in(&last), calls_in(&last)), (vec![101], Vec::new()));
}

#[test]
fn pages_are_dealt_to_the_cards_by_what_each_has_ahead_and_what_a_page_took_in_its_own_turns() {
    let cards = [0, 1].map(|number| device(DevicePlace::Card(number), 10 * GIB, 10 * GIB));
    let layout = package(1, ModelKind::Layout);
    let mut rig = outlining_on(cards.to_vec(), |facts| facts);
    rig.ask(1, crate::rig::waits(LAYOUT, 1_000_000));
    rig.pass(Duration::from_secs(1));
    rig.tick();
    rig.news(at_card(1), loaded(1, &layout));
    let share = |dealing: &mut Rig, first: u64| {
        let effects = (0..6).flat_map(|id| dealing.ask(1, call(first + id, LAYOUT, Lane::Bulk, page())));
        let handed = calls_in(&effects.collect::<Vec<AgentEffect>>());
        [0, 1].map(|card| handed.iter().filter(|one| one.worker == at_card(card)).count())
    };
    assert_eq!(share(&mut rig, 100), [3, 3]);
    for agent in 1..=6 {
        let card = at_card(u32::from(agent % 2 == 0));
        rig.news(card, WorkerNews::Waits { model: 1 });
        let [page, turn] = if agent % 2 == 0 { [30_000, 1_000] } else { [10_000, 90_000] };
        rig.news(card, outlined_in(agent, page));
        rig.news(card, WorkerNews::Turned { model: 1, micros: turn, waits: false });
    }
    assert_eq!(share(&mut rig, 200), [5, 1]);
}

fn told_ahead(effects: &[AgentEffect]) -> Option<u32> {
    effects.iter().find_map(|effect| {
        let AgentEffect::Tell { told: AgentTold::Facts { ahead, .. }, .. } = effect else { return None };
        Some(*ahead)
    })
}

#[test]
fn the_agent_hands_ahead_what_the_worker_told_and_tells_the_engine_as_much_whatever_the_model_runs_at_once() {
    for (kind, work) in [(ModelKind::Layout, page()), (ModelKind::Reading, crops())] {
        for window in [1, 5, 11] {
            let model = package(1, kind);
            let mut rig = joined_with(card_and_processor(), tariff());
            rig.uses(1, LAYOUT, &model);
            rig.sought(1, &[LAYOUT]);
            let facts = ModelFacts { window: ahead(window), ..facts(&model) };
            let told = rig.news(worker(kind, CARD), WorkerNews::Loaded { model: 1, facts, micros: 5 });
            let asked = (0..20).flat_map(|id| rig.ask(1, call(100 + id, LAYOUT, Lane::Bulk, work.clone())));
            let handed = calls_in(&asked.collect::<Vec<AgentEffect>>()).len();
            assert_eq!((told_ahead(&told), u32::try_from(handed)), (Some(window), Ok(window)), "{kind:?}");
        }
    }
}
