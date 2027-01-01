use std::collections::VecDeque;
use std::time::Duration;

use sift_agent::machine::AgentEffect;
use sift_core::time::Moment;
use sift_proto::worker::{ModelFacts, PictureWindow, WorkerNews};

use crate::pages_ahead::{
    LAST_TURN, LAYOUT, TURN_WITH_MORE, at_card, calls_in, outlined, outlining_on, page, settled_in, turns_in,
};
use crate::rig::{Lane, Rig, SEATS, call, card_and_processor};

const CARRIED: Duration = Duration::from_millis(18);
const RUN: Duration = Duration::from_millis(40);
const TOLD_ON: Duration = Duration::from_micros(200);
const MOST_EVENTS: usize = 10_000;

struct FakeCard {
    rig: Rig,
    most: u32,
    events: Vec<CardEvent>,
    link_free: Moment,
    arrived: VecDeque<u64>,
    running: Vec<u64>,
    roused: bool,
    rested: Option<Moment>,
    idle: Duration,
    answered: Vec<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CardNews {
    Arrives(u64),
    Turns,
    Ends,
}

struct CardEvent {
    at: Moment,
    news: CardNews,
}

impl FakeCard {
    fn of(most: u32) -> Self {
        let told =
            |facts| ModelFacts { window: PictureWindow { calls: most.saturating_mul(2), bytes: 1 << 40 }, ..facts };
        let rig = outlining_on(card_and_processor(), told);
        let link_free = rig.now;
        Self {
            rig,
            most,
            events: Vec::new(),
            link_free,
            arrived: VecDeque::new(),
            running: Vec::new(),
            roused: false,
            rested: None,
            idle: Duration::ZERO,
            answered: Vec::new(),
        }
    }

    fn hear(&mut self, effects: &[AgentEffect]) {
        for one in calls_in(effects) {
            self.link_free = self.link_free.max(self.rig.now).after(CARRIED);
            self.events.push(CardEvent { at: self.link_free, news: CardNews::Arrives(one.agent) });
        }
        if turns_in(effects) > 0 {
            self.events.push(CardEvent { at: self.rig.now.after(TOLD_ON), news: CardNews::Turns });
        }
        self.answered.extend(settled_in(effects));
    }

    fn say(&mut self, news: WorkerNews) {
        let effects = self.rig.news(at_card(0), news);
        self.hear(&effects);
    }

    fn next(&mut self) -> bool {
        let first =
            self.events.iter().enumerate().min_by_key(|(place, event)| (event.at, *place)).map(|(place, _)| place);
        let Some(CardEvent { at, news }) = first.map(|place| self.events.remove(place)) else { return false };
        self.rig.now = at;
        match news {
            CardNews::Arrives(agent) => {
                self.arrived.push_back(agent);
                if self.running.is_empty() && !std::mem::replace(&mut self.roused, true) {
                    self.say(WorkerNews::Waits { model: 1 });
                }
            }
            CardNews::Turns => {
                let ended = self.rested.take();
                let rested = ended.map_or(Duration::ZERO, |since| at.since(since).saturating_sub(TOLD_ON));
                self.idle = self.idle.saturating_add(rested);
                let most = usize::try_from(self.most).unwrap_or(1).min(self.arrived.len());
                self.running = self.arrived.drain(..most).collect();
                let pages = u32::try_from(self.running.len()).unwrap_or(1);
                self.events.push(CardEvent { at: at.after(RUN.saturating_mul(pages)), news: CardNews::Ends });
            }
            CardNews::Ends => {
                self.rested = Some(at);
                for agent in std::mem::take(&mut self.running) {
                    self.say(outlined(agent));
                }
                self.roused = !self.arrived.is_empty();
                self.say(if self.roused { TURN_WITH_MORE } else { LAST_TURN });
            }
        }
        true
    }
}

fn assert_never_idle(most: u32) {
    let mut card = FakeCard::of(most);
    for id in 100..140 {
        let effects = card.rig.ask(1, call(id, LAYOUT, Lane::Bulk, page()));
        card.hear(&effects);
    }
    let events = (0..MOST_EVENTS).take_while(|_| card.next()).count();
    assert!(events < MOST_EVENTS);
    assert_eq!(card.answered, (100..140).collect::<Vec<u64>>());
    assert_eq!(card.idle, Duration::ZERO, "{most} pages a run");
}

#[test]
fn a_card_waits_for_no_page_while_pages_wait() {
    assert_never_idle(1);
    assert_never_idle(SEATS);
}
