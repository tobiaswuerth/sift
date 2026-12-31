use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_model::unfit::Unfit;
use sift_plan::hosting::ModelId;
use sift_plan::hung::silent;
use sift_proto::agent::{AgentTold, CloseAnswer};
use sift_proto::asks::PackageAt;
use sift_proto::stream::receive;
use sift_proto::worker::{SIGN_EVERY, VERSION, WorkerNews, WorkerOrder};
use sift_sched::pool::unbroken;
use sift_store::failure::Failure;

use crate::calls::MOST_IN_HAND;
use crate::devices::DeviceReader;
use crate::driving::take;
use crate::greeting::{
    Admitting, AgentHeard, EngineDoor, EnginesJoined, Greeter, PackageLocator, Spawning, admit, write_on,
};
use crate::known::{DevicesSampled, Pricer, WorkerKey};
use crate::machine::{AgentEffect, AgentEvent, Machine, at_work, package_loading};
use crate::rechecking::{ChecksKept, Recheck};
use crate::telling::held;
use crate::workers::{WorkerLeave, WorkerStarter, WorkerWires};

pub const EVENTS_AHEAD: usize = 1 << 10;
pub const WORKER_ORDERS_AHEAD: usize = 64;
const WORKER_DEAF: &str = "the model worker took no order for ten seconds and was ended";
const ORDERS_UNSTARTED: &str = "no order could be queued for the model worker";
const WORKER_GONE: &str = "the model worker ended";
const FILES_UNREAD: &str = "the model's files there could not be read";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentStay {
    WhileNeeded,
    Always,
}

pub struct AgentMeans {
    pub clock: Arc<dyn Clock>,
    pub starter: Box<dyn WorkerStarter>,
    pub reader: Box<dyn DeviceReader>,
    pub pricer: Box<dyn Pricer>,
    pub token: String,
    pub lying: PackageLocator,
    pub stays: AgentStay,
    pub spawn: Spawning,
    pub stop: Arc<AtomicBool>,
    pub checks: Option<ChecksKept>,
}

struct WorkerHeld {
    out: SyncSender<WorkerOrder>,
    end: Box<dyn FnMut(WorkerLeave) + Send>,
    worked: Box<dyn Fn() -> Option<u64> + Send>,
    life: u64,
    behind: VecDeque<WorkerOrder>,
    stuck: Option<Moment>,
}

impl WorkerHeld {
    fn dismiss(&self) {
        drop(self.out.try_send(WorkerOrder::Bye));
    }

    fn queue(&mut self, order: WorkerOrder, now: Moment) -> bool {
        if !self.behind.is_empty() {
            let room = self.behind.len() < MOST_IN_HAND;
            if room {
                self.behind.push_back(order);
            }
            return room;
        }
        if let Err(TrySendError::Full(unsent)) = self.out.try_send(order) {
            self.behind.push_back(unsent);
            self.stuck = Some(now);
        }
        true
    }

    fn flush(&mut self, now: Moment) -> bool {
        while let Some(order) = self.behind.pop_front() {
            match self.out.try_send(order) {
                Ok(()) => self.stuck = Some(now),
                Err(TrySendError::Full(unsent)) => {
                    self.behind.push_front(unsent);
                    break;
                }
                Err(TrySendError::Disconnected(_)) => self.behind.clear(),
            }
        }
        if self.behind.is_empty() {
            self.stuck = None;
        }
        !self.stuck.is_some_and(|since| silent(since, now))
    }
}

fn watch(mut reader: Box<dyn DeviceReader>, clock: &dyn Clock, events: &SyncSender<AgentHeard>, stop: &AtomicBool) {
    let mut told = || {
        let at = clock.now();
        let sampled = DevicesSampled { read: reader.read(), at };
        events.send(AgentHeard::Event(AgentEvent::Read(sampled))).is_ok()
    };
    while !stop.load(Ordering::SeqCst) && told() {
        clock.rest(SIGN_EVERY);
    }
}

struct WorkerLife {
    worker: WorkerKey,
    life: u64,
    events: SyncSender<AgentHeard>,
}

impl WorkerLife {
    fn pass(&self, event: AgentEvent) -> bool {
        self.events.send(AgentHeard::Worker { worker: self.worker, life: self.life, event }).is_ok()
    }

    fn relay(&self, mut from: Box<dyn Read + Send>) {
        let worker = self.worker;
        let mut passing = true;
        let why = loop {
            match receive::<WorkerNews>(&mut from) {
                Ok(Some(_)) if !passing => return,
                Ok(Some(news)) => passing = self.pass(AgentEvent::News { worker, news }),
                Ok(None) => break WORKER_GONE.to_owned(),
                Err(error) => break format!("{WORKER_GONE}: {error}"),
            }
        };
        self.pass(AgentEvent::Ended { worker, why });
    }
}

struct Shell {
    machine: Machine,
    clock: Arc<dyn Clock>,
    starter: Box<dyn WorkerStarter>,
    spawn: Spawning,
    engines: Arc<Mutex<EnginesJoined>>,
    workers: BTreeMap<WorkerKey, WorkerHeld>,
    lives: u64,
    events: SyncSender<AgentHeard>,
    owed: VecDeque<AgentEvent>,
    stays: AgentStay,
    stop: Arc<AtomicBool>,
    checks: Option<ChecksKept>,
    busy: Arc<AtomicBool>,
}

struct WorkerPipes {
    to: Box<dyn Write + Send>,
    from: Box<dyn Read + Send>,
}

fn attach(spawn: &Spawning, living: WorkerLife, pipes: WorkerPipes) -> io::Result<SyncSender<WorkerOrder>> {
    let WorkerPipes { to, from } = pipes;
    let (out, waiting) = sync_channel(WORKER_ORDERS_AHEAD);
    out.try_send(WorkerOrder::Hello { version: VERSION }).map_err(|_full| io::Error::other(ORDERS_UNSTARTED))?;
    spawn("sift-agent-worker".to_owned(), Box::new(move || living.relay(from)))?;
    spawn("sift-agent-orders".to_owned(), Box::new(move || write_on(to, &waiting)))?;
    Ok(out)
}

fn ticking(workers: &BTreeMap<WorkerKey, WorkerHeld>) -> Vec<AgentEvent> {
    let sampled = workers.iter().map(|(worker, held)| AgentEvent::Worked { worker: *worker, used: (held.worked)() });
    sampled.chain(std::iter::once(AgentEvent::Tick)).collect()
}

fn distrust(shell: &Shell, worker: WorkerKey, event: &AgentEvent) {
    let ended = matches!(event, AgentEvent::Ended { .. });
    if let Some(package) = ended.then(|| package_loading(&shell.machine, worker)).flatten() {
        shell.checks.iter().for_each(|kept| kept.distrust(&package));
    }
}

fn unopened(package: &PackageAt, why: &dyn fmt::Display) -> Unfit {
    Unfit::Unreadable(Failure::Refused {
        path: PathBuf::from(&package.folder),
        reason: format!("{FILES_UNREAD}: {why}"),
    })
}

fn open(shell: &mut Shell, model: ModelId, package: PackageAt) {
    let Some(opening) = shell.machine.pricer.opening(&package) else { return };
    let (events, at) = (shell.events.clone(), package.clone());
    let reading = move || {
        let pricer = unbroken(opening).unwrap_or_else(|lost| Err(unopened(&at, &lost)));
        drop(events.send(AgentHeard::Event(AgentEvent::Opened { model, package: at, pricer })));
    };
    if let Err(error) = (shell.spawn)("sift-agent-pricing".to_owned(), Box::new(reading)) {
        let pricer = Err(unopened(&package, &error));
        shell.owed.push_back(AgentEvent::Opened { model, package, pricer });
    }
}

impl Shell {
    fn tell(&mut self, engine: u32, told: AgentTold) {
        let sent = locked(&self.engines).held.get(&engine).map(|held| held.out.try_send(told));
        if matches!(sent, Some(Err(_))) {
            locked(&self.engines).held.remove(&engine);
            self.owed.push_back(AgentEvent::Left { engine });
        }
    }

    fn start(&mut self, worker: WorkerKey) -> io::Result<()> {
        let WorkerWires { to, from, mut end, worked } = self.starter.start(worker)?;
        self.lives = self.lives.saturating_add(1);
        let living = WorkerLife { worker, life: self.lives, events: self.events.clone() };
        match attach(&self.spawn, living, WorkerPipes { to, from }) {
            Ok(out) => {
                let held = WorkerHeld { out, end, worked, life: self.lives, behind: VecDeque::new(), stuck: None };
                self.workers.insert(worker, held);
                Ok(())
            }
            Err(error) => {
                end(WorkerLeave::AtOnce);
                Err(error)
            }
        }
    }

    fn order(&mut self, worker: WorkerKey, order: WorkerOrder) {
        let now = self.clock.now();
        if self.workers.get_mut(&worker).is_some_and(|held| !held.queue(order, now)) {
            self.end(worker);
            self.owed.push_back(AgentEvent::Ended { worker, why: WORKER_DEAF.to_owned() });
        }
    }

    fn flush(&mut self, now: Moment) {
        let unheard = |(worker, held): (&WorkerKey, &mut WorkerHeld)| (!held.flush(now)).then_some(*worker);
        let deaf: Vec<WorkerKey> = self.workers.iter_mut().filter_map(unheard).collect();
        for worker in deaf {
            self.end(worker);
            self.take(AgentEvent::Ended { worker, why: WORKER_DEAF.to_owned() });
        }
    }

    fn end(&mut self, worker: WorkerKey) {
        if let Some(mut held) = self.workers.remove(&worker) {
            (held.end)(WorkerLeave::AtOnce);
        }
    }

    fn close(&mut self) {
        let mut leaving: Vec<WorkerHeld> = std::mem::take(&mut self.workers).into_values().collect();
        leaving.iter().for_each(WorkerHeld::dismiss);
        for held in &mut leaving {
            (held.end)(WorkerLeave::InOrder);
        }
    }

    fn carry(&mut self, effect: AgentEffect) {
        match effect {
            AgentEffect::Open { model, package } => open(self, model, package),
            AgentEffect::Tell { engine, told } => self.tell(engine, told),
            AgentEffect::Part { engine } => {
                locked(&self.engines).held.remove(&engine);
            }
            AgentEffect::Start { worker } => {
                if let Err(error) = self.start(worker) {
                    self.owed.push_back(AgentEvent::Ended { worker, why: error.to_string() });
                }
            }
            AgentEffect::Order { worker, order } => self.order(worker, order),
            AgentEffect::End { worker } => self.end(worker),
            AgentEffect::Close => self.stop.store(true, Ordering::SeqCst),
        }
    }

    fn take(&mut self, event: AgentEvent) {
        self.owed.push_back(event);
        while let Some(next) = self.owed.pop_front() {
            for effect in take(&mut self.machine, self.clock.now(), next) {
                self.carry(effect);
            }
        }
    }

    fn hear(&mut self, heard: AgentHeard) {
        match heard {
            AgentHeard::Event(event) => self.take(event),
            AgentHeard::Worker { worker, life, event } => {
                if self.workers.get(&worker).is_some_and(|held| held.life == life) {
                    distrust(self, worker, &event);
                    self.take(event);
                } else if matches!(event, AgentEvent::Ended { .. }) {
                    self.take(AgentEvent::ProcessEnded { worker });
                }
            }
            AgentHeard::Gone { engine, why } => {
                if let Some(reason) = why {
                    self.tell(engine, AgentTold::Refused { call: 0, reason });
                }
                locked(&self.engines).held.remove(&engine);
                self.take(AgentEvent::Left { engine });
            }
            AgentHeard::Ending { out } => drop(out.try_send(CloseAnswer::Held(held(&self.machine, self.clock.now())))),
            AgentHeard::Close => self.stop.store(true, Ordering::SeqCst),
        }
    }

    fn run(&mut self, heard: &Receiver<AgentHeard>) {
        let (mut ticked, mut busy): (Moment, Moment) = (self.clock.now(), self.clock.now());
        while !self.stop.load(Ordering::SeqCst) {
            heard.recv_timeout(SIGN_EVERY).into_iter().for_each(|arrived| self.hear(arrived));
            let now = self.clock.now();
            self.flush(now);
            let due = now.since(ticked) >= SIGN_EVERY;
            ticked = if due { now } else { ticked };
            for event in if due { ticking(&self.workers) } else { Vec::new() } {
                self.take(event);
            }
            self.busy.store(at_work(&self.machine), Ordering::SeqCst);
            if !self.machine.idle() {
                busy = now;
            }
            if self.stays == AgentStay::WhileNeeded && silent(busy, now) {
                break;
            }
        }
        self.close();
    }
}

pub fn serve(means: AgentMeans, doors: Vec<Box<dyn EngineDoor>>) -> io::Result<()> {
    let AgentMeans { clock, starter, mut reader, pricer, token, lying, stays, spawn, stop, checks } = means;
    let (events, heard) = sync_channel(EVENTS_AHEAD);
    let engines = Arc::new(Mutex::new(EnginesJoined::default()));
    let greeter = Arc::new(Greeter {
        token,
        lying,
        engines: Arc::clone(&engines),
        events: events.clone(),
        spawn: Arc::clone(&spawn),
        clock: Arc::clone(&clock),
    });
    let mut shell = Shell {
        machine: Machine::new(pricer),
        clock: Arc::clone(&clock),
        starter,
        spawn: Arc::clone(&spawn),
        engines,
        workers: BTreeMap::new(),
        lives: 0,
        events: events.clone(),
        owed: VecDeque::new(),
        stays,
        stop: Arc::clone(&stop),
        checks,
        busy: Arc::new(AtomicBool::new(true)),
    };
    let at = shell.clock.now();
    shell.take(AgentEvent::Read(DevicesSampled { read: reader.first(), at }));
    for door in doors {
        let admitting = Admitting {
            greeter: Arc::clone(&greeter),
            places: Arc::new(Mutex::new(0)),
            spawn: Arc::clone(&spawn),
            clock: Arc::clone(&clock),
            stop: Arc::clone(&stop),
        };
        spawn("sift-agent-door".to_owned(), Box::new(move || admit(door, &admitting)))?;
    }
    if let Some(kept) = shell.checks.clone() {
        let (clock, busy, stop) = (Arc::clone(&clock), Arc::clone(&shell.busy), Arc::clone(&stop));
        let recheck = Recheck { kept, clock, events: events.clone(), busy, stop };
        spawn("sift-agent-recheck".to_owned(), Box::new(move || recheck.run()))?;
    }
    let stopped = Arc::clone(&stop);
    spawn("sift-agent-devices".to_owned(), Box::new(move || watch(reader, clock.as_ref(), &events, &stopped)))?;
    shell.run(&heard);
    stop.store(true, Ordering::SeqCst);
    locked(&shell.engines).held.clear();
    Ok(())
}
