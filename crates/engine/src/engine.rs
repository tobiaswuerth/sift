use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_convert::{CONVERT_DEADLINE, Converters};
use sift_core::held::locked;
use sift_core::time::Moment;
use sift_encode::worker::Program;
use sift_sched::pool::Pool;
use sift_store::lock::Lock;

use crate::access::Granted;
use crate::call::Call;
use crate::config::Config;
use crate::far::Far;
use crate::fault::Fault;
use crate::halt::Halt;
use crate::handle::Handling;
use crate::home::{Home, standing};
use crate::jobs::Jobs;
use crate::reply::Reply;
use crate::setup::Setup;
use crate::starter::Starter;
use crate::veil::told;

const REOPEN_AFTER: Duration = Duration::from_secs(30);
const STOPPED_SYNC: &str = "the engine stopped while a sync was running: run `sift sync` again to finish it";
const ONLY_AGENT: &str = "this token reaches search, read, collections and sync only, not ";

#[derive(Clone)]
pub struct Options {
    pub program: Program,
    pub converter: PathBuf,
    pub deadline: Duration,
    pub threads: usize,
    pub starter: Starter,
}

pub struct Engine {
    home: Home,
    halt: Halt,
    options: Options,
    pool: Arc<Pool>,
    jobs: Arc<Jobs>,
    converters: Arc<Converters>,
    far: Arc<dyn Far>,
    setup: Mutex<Arc<Setup>>,
    used: Mutex<Moment>,
    _lock: Lock,
}

impl Engine {
    pub fn open(home: Home, options: Options, far: Arc<dyn Far>) -> Result<Self, Fault> {
        standing(&home)?;
        let lock = Lock::hold(&home.folder)?;
        let loaded = standing(&home)?;
        let pool = Pool::staffed(options.threads, Arc::clone(&home.clock), options.starter.as_ref())
            .map_err(|error| Fault::Failed(format!("the engine's threads could not be started: {error}")))?;
        let setup = Mutex::new(Arc::new(Setup::build(&home, &options.program, &options.starter, loaded, None)));
        let jobs = Arc::new(Jobs::new(Arc::clone(&home.clock), Arc::clone(&options.starter)));
        let converters = Converters::spawned(&options.converter, Arc::clone(&home.clock), CONVERT_DEADLINE);
        let used = Mutex::new(home.clock.now());
        Ok(Self {
            home,
            halt: Halt::default(),
            options,
            pool: Arc::new(pool),
            jobs,
            converters,
            far,
            setup,
            used,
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

    pub fn config(&self) -> Result<Config, Fault> {
        Ok(self.setup()?.config.clone())
    }

    pub fn call(&self, call: &Call) -> Result<Reply, Fault> {
        call_with(self, call, &Granted::Everything)
    }

    pub fn rest(&self) {
        let setup = Arc::clone(&locked(&self.setup));
        if let Some(slot) = &setup.encoders {
            slot.rest();
        }
        if let Some(slot) = &setup.rankers {
            slot.rest();
        }
        self.converters.rest();
    }

    pub fn close(&self) -> Result<(), Fault> {
        let syncing = self.jobs.running();
        let closed = self.pool.close();
        if syncing {
            return Err(Fault::Failed(STOPPED_SYNC.to_owned()));
        }
        closed.map_err(Fault::failed)
    }

    #[must_use]
    pub fn idle(&self) -> Duration {
        if self.jobs.running() {
            return Duration::ZERO;
        }
        self.home.clock.now().since(*locked(&self.used))
    }

    fn handling(&self) -> Result<Handling<'_>, Fault> {
        Ok(Handling {
            home: &self.home,
            deadline: self.options.deadline,
            pool: &self.pool,
            jobs: &self.jobs,
            converters: &self.converters,
            far: self.far.as_ref(),
            setup: self.setup()?,
        })
    }

    fn setup(&self) -> Result<Arc<Setup>, Fault> {
        let loaded = standing(&self.home)?;
        let mut current = locked(&self.setup);
        let broken = current.local.values().any(Result::is_err);
        let changed = current.config != loaded.config || current.fault != loaded.fault;
        if changed || broken && self.home.clock.now().since(current.tried) >= REOPEN_AFTER {
            *current = Arc::new(Setup::build(
                &self.home,
                &self.options.program,
                &self.options.starter,
                loaded,
                Some(&current),
            ));
        }
        Ok(Arc::clone(&current))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.pool.close().ok();
    }
}

pub fn call_with(engine: &Engine, call: &Call, reach: &Granted) -> Result<Reply, Fault> {
    *locked(&engine.used) = engine.home.clock.now();
    if !matches!(reach, Granted::Everything) && matches!(call, Call::Status | Call::Stop) {
        return Err(Fault::Refused(format!("{ONLY_AGENT}{}", call.name())));
    }
    told(reach, answered(engine, call, reach))
}

fn answered(engine: &Engine, call: &Call, reach: &Granted) -> Result<Reply, Fault> {
    match call {
        Call::Search(searched) => engine.handling()?.search(searched, reach).map(Reply::Answer),
        Call::Read(reading) => engine.handling()?.read(reading, reach).map(Reply::Documents),
        Call::Collections => engine.handling()?.collections(reach).map(Reply::Collections),
        Call::Sync(syncing) => engine.handling()?.sync(syncing, reach).map(Reply::Synced),
        Call::Status => engine.handling()?.status().map(|status| Reply::Status(Box::new(status))),
        Call::Stop => {
            engine.halt.ask();
            Ok(Reply::Stopping)
        }
    }
}
