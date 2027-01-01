use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::engine::{Engine, Options};
use sift_engine::reply::{LeftUndone, ModelStatus, Reply, Status, SyncPhase, Synced};
use sift_proto::asks::EngineAsk;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::both::unanswering;
use crate::meaning::{Meant, meant};
use crate::relay::Relay;
use crate::rig::{
    Tested, Unplugged, Wait, answered, counting, host, listed, options, places, searching, settled, status, sync,
};
use crate::toldagent::ToldAgent;
use crate::twin::{FAR_WHY, OWN_WHY, package_of, unable_own};

const TRY: Duration = Duration::from_secs(10);

struct Afar {
    engine: Arc<Engine>,
    relay: Relay,
    served: Serving,
    kit: Meant,
    own: ToldAgent,
    syncing: Arc<AtomicUsize>,
}

fn afar(manner: Manner) -> Result<Afar, Box<dyn std::error::Error>> {
    let kit = meant()?;
    let served = Serving::with("tok", WorkerScript::new(Fake::with("m", manner)))?;
    let relay = Relay::to(&served.address)?;
    kit.rig.serve(&format!("tok@{}", relay.address))?;
    let own = unable_own(package_of(&kit.rig)?);
    let syncing = Arc::new(AtomicUsize::new(0));
    let starter = counting("sift-sync", Arc::clone(&syncing));
    let chosen = Options { agent: own.own(), starter, ..options(&kit.rig) };
    let engine = Arc::new(Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?);
    Ok(Afar { engine, relay, served, kit, own, syncing })
}

type Waiting = JoinHandle<Result<Vec<Synced>, String>>;

impl Afar {
    fn waiting(&self) -> Waiting {
        let asking = Arc::clone(&self.engine);
        std::thread::spawn(move || sync(&asking, &[], Wait::Pages).map_err(|error| error.to_string()))
    }

    fn asked_here(&self) -> usize {
        self.own.heard().iter().filter(|ask| matches!(ask, EngineAsk::Call(_))).count()
    }

    fn joins_settled(&self) -> Tested {
        status(&self.engine).map(drop)
    }

    fn sync_goes_on_for(&self, rounds: usize, waiting: &Waiting) -> Tested {
        for _ in 0..rounds {
            self.joins_settled()?;
            let (dialled, asked) = (self.relay.turned_away(), self.asked_here());
            self.kit.rig.clock.advance(TRY);
            let tried = || self.relay.turned_away() > dialled && self.asked_here() > asked;
            until(|| tried() || waiting.is_finished());
        }
        Ok(())
    }

    fn sentence(&self) -> Result<String, Box<dyn std::error::Error>> {
        let address = &self.relay.address;
        let agents = status(&self.engine)?.agents;
        let named = agents.into_iter().find(|agent| agent.agent == *address).ok_or("the named agent")?;
        let cause = named.fault.ok_or("a fault of the named agent")?;
        assert!(!named.refused, "{cause}");
        Ok(format!("{}; this machine: {OWN_WHY}", unanswering(address, &cause)))
    }

    fn back(&self) -> Tested {
        self.joins_settled()?;
        self.relay.mend();
        self.served.resume();
        self.kit.rig.clock.advance(TRY);
        Ok(())
    }
}

fn heard(waiting: Waiting) -> Result<Synced, Box<dyn std::error::Error>> {
    let told = waiting.join().map_err(|_broke| "the caller broke off")??;
    Ok(told.into_iter().next().ok_or("one collection")?)
}

#[test]
fn a_sync_whose_agent_elsewhere_goes_in_mid_call_waits_for_it_and_ends_whole_once_it_is_back() -> Tested {
    let far = afar(Manner { pausing_at: Some(0), ..Manner::default() })?;
    let first = far.waiting();
    until(|| !far.served.asked().is_empty());
    far.relay.cut();
    until(|| far.relay.turned_away() > 0);
    far.sync_goes_on_for(3, &first)?;
    let (seen, sentence) = (status(&far.engine)?, far.sentence()?);
    let syncing = seen.collections.first().and_then(|one| one.described.syncing);
    far.back()?;
    let told = heard(first)?;
    assert_eq!((told.phase, told.fault, told.note, told.encoded), (SyncPhase::Done, None, None, 3));
    assert_eq!((syncing, seen.model), (Some(SyncPhase::Meaning), ModelStatus::Unanswered(sentence)));
    Ok(())
}

#[test]
fn a_sync_begun_while_the_agent_elsewhere_is_gone_says_which_agent_it_waits_for() -> Tested {
    let far = afar(Manner::default())?;
    far.relay.cut();
    let sentence = far.sentence()?;
    let told = sync(&far.engine, &[], Wait::Words)?.pop().ok_or("one collection")?;
    assert_eq!((told.phase, told.fault, told.note), (SyncPhase::Meaning, None, Some(sentence)));
    far.back()?;
    settled(&far.engine);
    assert_eq!(listed(&far.engine)?.first().map(|one| one.encoded), Some(3));
    Ok(())
}

#[test]
fn a_stop_ends_the_wait_for_an_agent_elsewhere_and_says_what_it_cut_off() -> Tested {
    let far = afar(Manner::default())?;
    far.relay.cut();
    far.sentence()?;
    let first = far.waiting();
    far.sync_goes_on_for(3, &first)?;
    let note = "a sync of `notes` was still running: `sift sync` finishes it";
    assert_eq!(far.engine.call(&Call::Stop)?, Reply::Stopping { note: Some(note.to_owned()) });
    let told = heard(first)?;
    let stopped = "the engine stopped while a sync was running: run `sift sync` again to finish it";
    assert_eq!((told.fault.as_deref(), told.note), (Some(stopped), None));
    settled(&far.engine);
    assert_eq!(far.engine.close(), Ok(LeftUndone::Sync { collections: vec!["notes".to_owned()] }));
    until(|| far.syncing.load(Ordering::SeqCst) == 0);
    Ok(())
}

#[test]
fn a_sync_whose_agent_elsewhere_is_taken_out_of_the_settings_says_so_and_the_next_one_goes_on_without_it() -> Tested {
    let far = afar(Manner::default())?;
    far.relay.cut();
    let first = far.waiting();
    far.sync_goes_on_for(1, &first)?;
    far.kit.rig.configure(|config| (config.agent, config.agent_certificate) = (None, None))?;
    let agents = status(&far.engine)?.agents;
    assert_eq!(agents.iter().map(|agent| agent.agent.as_str()).collect::<Vec<_>>(), ["this machine"]);
    let taken = "meaning: the settings name no other agent any more: sync again to encode on this machine";
    assert_eq!(heard(first)?.fault.as_deref(), Some(taken));
    let next = sync(&far.engine, &[], Wait::Meaning)?.pop().ok_or("one collection")?;
    assert_eq!(next.fault, Some(format!("meaning: {OWN_WHY}")));
    Ok(())
}

#[test]
fn a_search_while_the_agent_elsewhere_is_gone_answers_by_words_and_says_which_agent_is_silent() -> Tested {
    let far = afar(Manner::default())?;
    assert_eq!(sync(&far.engine, &[], Wait::Meaning)?.pop().and_then(|one| one.fault), None);
    settled(&far.engine);
    far.relay.cut();
    until(|| status(&far.engine).is_ok_and(|_| far.relay.turned_away() > 0));
    far.joins_settled()?;
    let tried = far.relay.turned_away();
    let found = answered(&far.engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(places(&found), ["notes/a.md:1-1"]);
    assert_eq!(found.partial, Some(format!("meaning was left out: {}", far.sentence()?)));
    assert_eq!(far.relay.turned_away(), tried);
    far.back()?;
    until(|| answered(&far.engine, &searching(&["amber"], &[], 4_000)).is_ok_and(|again| again.partial.is_none()));
    Ok(())
}

#[test]
fn the_first_search_of_an_engine_whose_agent_elsewhere_is_gone_names_that_agent() -> Tested {
    let far = afar(Manner::default())?;
    sync(&far.engine, &[], Wait::Meaning)?;
    settled(&far.engine);
    let Afar { engine, relay, served, kit, .. } = far;
    drop(engine);
    relay.cut();
    let own = unable_own(package_of(&kit.rig)?);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let fresh = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let found = answered(&fresh, &searching(&["amber"], &[], 4_000))?;
    let partial = found.partial.ok_or("a reason")?;
    let cause = status(&fresh)?.agents.pop().and_then(|named| named.fault).ok_or("the cause")?;
    let sentence = unanswering(&relay.address, &cause);
    assert_eq!(partial, format!("meaning was left out: {sentence}; this machine: {OWN_WHY}"));
    drop(served);
    Ok(())
}

#[test]
fn where_the_agent_of_this_machine_runs_the_model_a_sync_waits_for_no_other() -> Tested {
    let kit = meant()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    let relay = Relay::to(&served.address)?;
    relay.cut();
    kit.rig.serve(&format!("tok@{}", relay.address))?;
    host(&kit.rig, &served);
    let engine = kit.rig.engine()?;
    let told = sync(&engine, &[], Wait::Meaning)?.pop().ok_or("one collection")?;
    assert_eq!((told.phase, told.fault, told.note, told.encoded), (SyncPhase::Done, None, None, 3));
    settled(&engine);
    assert_eq!(answered(&engine, &searching(&["amber"], &[], 4_000))?.partial, None);
    Ok(())
}

#[test]
fn an_agent_elsewhere_that_answers_that_it_cannot_run_the_model_ends_the_sync_with_both_reasons() -> Tested {
    let kit = meant()?;
    let (own, far) = (unable_own(package_of(&kit.rig)?), ToldAgent::default());
    far.unable(FAR_WHY);
    let address = far.listening()?;
    kit.rig.serve(&format!("tok@{address}"))?;
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let told = sync(&engine, &[], Wait::Meaning)?.pop().ok_or("one collection")?;
    let both = format!("meaning: this machine: {OWN_WHY}; {address}: {FAR_WHY}");
    assert_eq!((told.phase, told.fault, told.encoded), (SyncPhase::Done, Some(both), 0));
    settled(&engine);
    Ok(())
}

#[test]
fn an_engine_at_rest_joins_an_agent_elsewhere_again_that_went_and_came_back() -> Tested {
    let far = afar(Manner::default())?;
    sync(&far.engine, &[], Wait::Meaning)?;
    settled(&far.engine);
    far.relay.cut();
    until(|| {
        far.engine.rest();
        far.relay.turned_away() > 0
    });
    far.back()?;
    let carried = far.relay.carried();
    until(|| {
        far.engine.rest();
        far.relay.carried() > carried
    });
    until(|| answered(&far.engine, &searching(&["amber"], &[], 4_000)).is_ok_and(|found| found.partial.is_none()));
    assert_eq!(far.relay.carried(), carried + 1);
    Ok(())
}

#[test]
fn an_agent_elsewhere_that_comes_back_with_another_token_is_told_and_ends_the_sync() -> Tested {
    let far = afar(Manner::default())?;
    far.relay.cut();
    let first = far.waiting();
    far.sync_goes_on_for(1, &first)?;
    let changed = Serving::start("another", Fake::new("m"))?;
    far.relay.lead_to(&changed.address);
    far.back()?;
    let told = heard(first)?;
    let wrong = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";
    let both = format!("meaning: this machine: {OWN_WHY}; {}: {wrong}", far.relay.address);
    assert_eq!((told.phase, told.fault, told.encoded), (SyncPhase::Done, Some(both), 0));
    Ok(())
}

struct Flapping {
    engine: Arc<Engine>,
    relay: Relay,
    far: ToldAgent,
    kit: Meant,
    first: Waiting,
    _own: ToldAgent,
}

fn flapping(losses: usize) -> Result<Flapping, Box<dyn std::error::Error>> {
    let kit = meant()?;
    let (own, far) = (unable_own(package_of(&kit.rig)?), ToldAgent::default());
    far.fetching(package_of(&kit.rig)?);
    let relay = Relay::to(&far.listening()?)?;
    kit.rig.serve(&format!("tok@{}", relay.address))?;
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Arc::new(Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?);
    let asking = Arc::clone(&engine);
    let first = std::thread::spawn(move || sync(&asking, &[], Wait::Pages).map_err(|error| error.to_string()));
    let flapping = Flapping { engine, relay, far, kit, first, _own: own };
    let line =
        Line { engine: &flapping.engine, relay: &flapping.relay, far: &flapping.far, clock: &flapping.kit.rig.clock };
    (1..=losses).try_for_each(|loss| line.lose(loss, || flapping.first.is_finished()))?;
    Ok(flapping)
}

pub(crate) struct Line<'a> {
    pub(crate) engine: &'a Engine,
    pub(crate) relay: &'a Relay,
    pub(crate) far: &'a ToldAgent,
    pub(crate) clock: &'a Still,
}

impl Line<'_> {
    pub(crate) fn lose(&self, loss: usize, over: impl Fn() -> bool) -> Tested {
        until(|| calls_of(self.far) == loss);
        let turned_away = self.relay.turned_away();
        self.relay.cut();
        until(|| self.relay.turned_away() > turned_away || over());
        status(self.engine)?;
        self.relay.mend();
        self.clock.advance(TRY);
        Ok(())
    }
}

pub(crate) fn lost_twice_or_more(relay: &Relay, times: u32) -> String {
    format!("the agent at {} was lost {times} times while it held the same passages", relay.address)
}

#[test]
fn a_sync_whose_agent_elsewhere_is_lost_twice_over_the_same_passages_says_so_and_ends_whole() -> Tested {
    let two = flapping(2)?;
    until(|| calls_of(&two.far) == 3);
    let note = lost_twice_or_more(&two.relay, 2);
    until(|| status(&two.engine).is_ok_and(|seen| noted(&seen).as_ref() == Some(&note)));
    assert_eq!(status(&two.engine)?.agents.pop().and_then(|agent| agent.fault), None);
    two.far.files_are_here();
    let told = heard(two.first)?;
    assert_eq!((told.phase, told.fault, told.encoded, told.restarts), (SyncPhase::Done, None, 3, 2));
    assert_eq!(noted(&status(&two.engine)?), None);
    Ok(())
}

#[test]
fn a_sync_whose_agent_elsewhere_is_lost_three_times_over_the_same_passages_sends_them_in_parts_and_ends_whole() -> Tested
{
    let three = flapping(3)?;
    until(|| calls_of(&three.far) == 4);
    three.far.files_are_here();
    let told = heard(three.first)?;
    let left_out = told.numberless;
    assert_eq!((told.phase, told.fault, told.encoded, left_out, told.restarts), (SyncPhase::Done, None, 3, 0, 3));
    assert_eq!(noted(&status(&three.engine)?), None);
    Ok(())
}

pub(crate) fn calls_of(far: &ToldAgent) -> usize {
    far.heard().iter().filter(|ask| matches!(ask, EngineAsk::Call(_))).count()
}

pub(crate) fn noted(seen: &Status) -> Option<String> {
    seen.collections.first()?.described.note.clone()
}
