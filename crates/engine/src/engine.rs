use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Helpers;
use sift_core::time::{Clock, Moment};
use sift_encode::{look_again, rejoin};
use sift_index::collection::note_doubts;
use sift_sched::pool::{Naps, Pool};
use sift_store::clock::Calendar;
use sift_store::lock::Lock;

use crate::access::Granted;
use crate::call::Call;
use crate::config::Config;
use crate::far::Far;
use crate::fault::Fault;
use crate::halt::Halt;
use crate::handle::Handling;
use crate::home::{Home, Standing, standing, stood};
use crate::jobs::{Jobs, let_go, unfinished};
use crate::models::{Outfit, OwnAgent};
use crate::orders::Orders;
use crate::reading::{Readings, given_up};
use crate::reply::{LeftUndone, Reply};
use crate::setup::Setup;
use crate::starter::Starter;
use crate::veil::told;

const THREADS_END: Duration = Duration::from_millis(500);
const REOPEN_AFTER: Duration = Duration::from_secs(30);
const COMMAND: &str = "sift";
const ONLY_AGENT: &str = "this token reaches search, read, collections and sync only, not ";

#[derive(Clone)]
pub struct Options {
    pub agent: OwnAgent,
    pub converter: PathBuf,
    pub threads: usize,
    pub starter: Starter,
    pub calendar: Calendar,
    pub naps: Naps,
    pub pulse: Arc<dyn Clock>,
}

struct Usage {
    underway: usize,
    last: Moment,
}

pub struct Engine {
    home: Home,
    halt: Halt,
    options: Options,
    orders: Arc<Orders>,
    jobs: Arc<Jobs>,
    readings: Arc<Readings>,
    far: Arc<dyn Far>,
    usage: Mutex<Usage>,
    parted: OnceLock<()>,
    _lock: Lock,
}

impl Engine {
    pub fn open(home: Home, options: Options, far: Arc<dyn Far>) -> Result<Self, Fault> {
        standing(&home)?;
        let lock = Lock::hold(&home.folder)?;
        let loaded = standing(&home)?;
        let pool = Pool::paced(options.threads, Arc::clone(&home.clock), options.naps, options.starter.as_ref())
            .map_err(|error| Fault::Failed(format!("the engine's threads could not be started: {error}")))?;
        let helpers = pool.spare();
        let setup = Arc::new(Mutex::new(Arc::new(Setup::build(&home, &outfit(&options, &helpers), loaded, None))));
        let jobs = Arc::new(Jobs::new(Arc::clone(&home.clock), Arc::clone(&options.starter)));
        let (clock, starter) = (Arc::clone(&home.clock), Arc::clone(&options.starter));
        let orders = Arc::new(Orders { live: setup, pool: Arc::new(pool) });
        let readings = Arc::new(Readings::new(Arc::clone(&jobs), Arc::clone(&orders), clock, starter));
        let usage = Mutex::new(Usage { underway: 0, last: home.clock.now() });
        Ok(Self {
            home,
            halt: Halt::default(),
            options,
            orders,
            jobs,
            readings,
            far,
            usage,
            parted: OnceLock::new(),
            _lock: lock,
        })
    }

    #[must_use]
    pub const fn home(&self) -> &Home {
        &self.home
    }

    #[must_use]
    pub const fn halt(&self) -> &Halt {
        &self.halt
    }

    #[must_use]
    pub fn config(&self) -> Config {
        self.setup().config.clone()
    }

    pub fn call(&self, call: &Call) -> Result<Reply, Fault> {
        call_with(self, call, &Granted::Everything)
    }

    pub fn rest(&self) {
        let setup = Arc::clone(&locked(&self.orders.live));
        setup.converters.rest();
        if let Some(agents) = setup.models.agents.as_ref() {
            agents.rest(|| self.jobs.quiet(Duration::ZERO) && !self.readings.attended());
            rejoin(agents);
            look_again(agents);
        }
    }

    pub fn close(&self) -> Result<LeftUndone, Fault> {
        let collections = unfinished(&self.jobs);
        let read_out = self.readings.stop(THREADS_END) && !given_up(&self.readings);
        part(self);
        let closed = self.orders.pool.close();
        let setup = Arc::clone(&locked(&self.orders.live));
        let noted = setup.local.values().flatten().map(|held| note_doubts(&held.collection)).fold(Ok(()), Result::and);
        noted?;
        match (collections.is_empty(), closed) {
            (false, _) if read_out => Ok(LeftUndone::Sync { collections }),
            (false, _) => Ok(LeftUndone::SyncAndPages { collections }),
            (true, Err(stuck)) => Err(Fault::failed(stuck)),
            (true, Ok(())) if read_out => Ok(LeftUndone::Nothing),
            (true, Ok(())) => Ok(LeftUndone::Pages),
        }
    }

    #[must_use]
    pub fn idle(&self) -> Duration {
        let usage = locked(&self.usage);
        if usage.underway > 0 || !self.jobs.quiet(Duration::ZERO) || self.readings.attended() {
            return Duration::ZERO;
        }
        self.home.clock.now().since(usage.last)
    }

    fn handling(&self) -> Handling<'_> {
        Handling {
            home: &self.home,
            orders: &self.orders,
            jobs: &self.jobs,
            readings: &self.readings,
            halt: &self.halt,
            far: self.far.as_ref(),
            calendar: &self.options.calendar,
            setup: self.setup(),
        }
    }

    fn setup(&self) -> Arc<Setup> {
        let held = Arc::clone(&locked(&self.orders.live));
        if !stale(&held, &reread(&self.home, &held), self.home.clock.now()) {
            return held;
        }
        let mut current = locked(&self.orders.live);
        let mut loaded = reread(&self.home, &current);
        if stale(&current, &loaded, self.home.clock.now()) {
            if loaded.fault.is_some() {
                loaded.config.clone_from(&current.config);
            }
            let helpers = self.orders.pool.spare();
            *current = Arc::new(Setup::build(&self.home, &outfit(&self.options, &helpers), loaded, Some(&current)));
        }
        Arc::clone(&current)
    }
}

fn reread(home: &Home, held: &Setup) -> Standing {
    let unread = |fault: Fault| Standing { config: Config::default(), fault: Some(fault.to_string()) };
    stood(home, &held.config).unwrap_or_else(unread)
}

fn stale(setup: &Setup, loaded: &Standing, now: Moment) -> bool {
    let another = loaded.fault.is_none() && setup.config != loaded.config;
    let broken = || setup.local.values().any(Result::is_err);
    another || setup.fault != loaded.fault || broken() && now.since(setup.tried) >= REOPEN_AFTER
}

fn outfit<'a>(options: &'a Options, helpers: &'a Arc<dyn Helpers>) -> Outfit<'a> {
    let Options { agent, converter, starter, pulse, .. } = options;
    Outfit { own: agent, converter, starter, helpers, pulse }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.readings.stop(Duration::ZERO);
        part(self);
        self.orders.pool.close().ok();
    }
}

struct Using<'a> {
    engine: &'a Engine,
}

impl<'a> Using<'a> {
    fn begin(engine: &'a Engine) -> Self {
        let mut usage = locked(&engine.usage);
        usage.underway = usage.underway.saturating_add(1);
        Self { engine }
    }
}

impl Drop for Using<'_> {
    fn drop(&mut self) {
        let mut usage = locked(&self.engine.usage);
        *usage = Usage { underway: usage.underway.saturating_sub(1), last: self.engine.home.clock.now() };
    }
}

pub fn call_with(engine: &Engine, call: &Call, reach: &Granted) -> Result<Reply, Fault> {
    let _using = Using::begin(engine);
    if !matches!(reach, Granted::Everything) && matches!(call, Call::Load(_) | Call::Status | Call::Stop) {
        return Err(Fault::Misasked(format!("{ONLY_AGENT}{}", call.name())));
    }
    told(reach, answered(engine, call, reach))
}

fn part(engine: &Engine) {
    engine.parted.get_or_init(|| let_go(&engine.jobs, THREADS_END));
}

fn underway(engine: &Engine) -> LeftUndone {
    let collections = unfinished(&engine.jobs);
    match (collections.is_empty(), given_up(&engine.readings)) {
        (true, false) => LeftUndone::Nothing,
        (true, true) => LeftUndone::Pages,
        (false, false) => LeftUndone::Sync { collections },
        (false, true) => LeftUndone::SyncAndPages { collections },
    }
}

fn answered(engine: &Engine, call: &Call, reach: &Granted) -> Result<Reply, Fault> {
    match call {
        Call::Search(searched) => engine.handling().search(searched, reach).map(Reply::Answer),
        Call::Read(reading) => engine.handling().read(reading, reach).map(Reply::Documents),
        Call::Collections => engine.handling().collections(reach).map(Reply::Collections),
        Call::Sync(syncing) => engine.handling().sync(syncing, reach).map(Reply::Synced),
        Call::Load(patience) => engine.handling().load(*patience).map(Reply::Loaded),
        Call::Status => engine.handling().status().map(|status| Reply::Status(Box::new(status))),
        Call::Stop => {
            engine.readings.stop(Duration::ZERO);
            engine.halt.ask();
            Ok(Reply::Stopping { note: underway(engine).told(COMMAND) })
        }
    }
}
