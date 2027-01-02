use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use sift_core::held::locked;
use sift_core::time::Clock;
use sift_encode::WorkerFault;
use sift_engine::access::{Grant, Rights};
use sift_engine::call::{AnswerTime, Call, Syncing};
use sift_engine::config::{Config, Origin};
use sift_engine::door::DOOR;
use sift_engine::engine::{Engine, Options};
use sift_engine::far::Far;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{Reply, SettingChanged, SettingsShown};
use sift_engine::starter::threaded;
use sift_engine::tokens::{self, Minted};
use sift_sched::pool::Naps;
use sift_serve::client::{Caller, EngineStart};
use sift_serve::far::HttpFar;
use sift_serve::host::{DoorWaits, Given as Opened, Host};
use sift_testkit::clock::Still;
use sift_testkit::kit::{MFA, VPN};
use sift_testkit::memory::Memory;
use sift_testkit::wire::{Response, request};
use tempfile::TempDir;

pub(crate) type Tested = Result<(), Box<dyn Error>>;

const NO_AGENT: &str = "no agent in this test";
pub(crate) const NOW: Duration = Duration::from_secs(2_000_000_000);
const WORKER_THREADS: usize = 2;
const NO_LOOK: Duration = Duration::from_hours(1);

pub(crate) fn options() -> Options {
    Options {
        agent: Arc::new(|| Err(WorkerFault::Unreachable(NO_AGENT.to_owned()))),
        converter: PathBuf::from("a-converter-that-does-not-exist"),
        threads: WORKER_THREADS,
        starter: threaded(),
        calendar: Arc::new(|| NOW),
        naps: Naps::default(),
        look: NO_LOOK,
        pulse: Arc::new(sift_testkit::clock::Still::default()),
    }
}

pub(crate) struct Rig {
    pub(crate) dir: TempDir,
    pub(crate) home: Home,
    pub(crate) files: Arc<Memory>,
}

impl Rig {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let files = Arc::new(Memory::from(Arc::clone(&clock)));
        let home = Home::new(&dir.path().join("home"), Arc::<Memory>::clone(&files), clock);
        Ok(Self { dir, home, files })
    }

    pub(crate) fn seeded() -> Result<Self, Box<dyn Error>> {
        let rig = Self::new()?;
        rig.home.write(&rig.notes()?)?;
        Ok(rig)
    }

    pub(crate) fn folder(&self, name: &str, files: &[(&str, &str)]) -> Result<PathBuf, Box<dyn Error>> {
        let root = self.dir.path().join("data").join(name);
        fs::create_dir_all(&root)?;
        for (path, text) in files {
            let place = root.join(path);
            if let Some(parent) = place.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(place, text)?;
        }
        Ok(root)
    }

    pub(crate) fn notes(&self) -> Result<Config, Box<dyn Error>> {
        let alpha = self.folder("alpha", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
        let beta = self.folder("beta", &[("keys/rotate.txt", "The wireguard keys rotate every quarter.")])?;
        Ok(folders(&[("alpha", &alpha), ("beta", &beta)]))
    }

    pub(crate) fn engine(&self) -> Result<Arc<Engine>, Fault> {
        self.engine_with(Arc::new(HttpFar::new(&self.home)))
    }

    pub(crate) fn engine_with(&self, far: Arc<dyn Far>) -> Result<Arc<Engine>, Fault> {
        self.engine_of(options(), far)
    }

    pub(crate) fn engine_of(&self, chosen: Options, far: Arc<dyn Far>) -> Result<Arc<Engine>, Fault> {
        Engine::open(self.home.clone(), chosen, far).map(Arc::new)
    }
}

pub(crate) fn far() -> HttpFar {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    HttpFar::new(&Home::new(Path::new("a-home-no-test-opens"), files, clock))
}

pub(crate) fn folders(pairs: &[(&str, &Path)]) -> Config {
    let mut config = Config::default();
    for (name, folder) in pairs {
        config.collections.insert((*name).to_owned(), Origin::Folder(folder.to_path_buf()));
    }
    config
}

pub(crate) const fn synced_words() -> Call {
    Call::Sync(Syncing { collections: Vec::new(), answer: Some(AnswerTime::OnceDone) })
}

pub(crate) fn json(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(bytes)
}

pub(crate) fn at(value: &Value, pointer: &str) -> String {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_owned()
}

pub(crate) const MARK: &str = "mine";

pub(crate) fn door_text(address: &str, token: &str) -> String {
    format!("{{\"address\":\"{address}\",\"token\":\"{token}\",\"mark\":\"{MARK}\"}}")
}

pub(crate) fn door_of(home: &Home) -> Result<(String, String), Box<dyn Error>> {
    let bytes = home.get(DOOR)?.ok_or("the door file is missing")?;
    let door = json(&bytes)?;
    Ok((at(&door, "/address"), at(&door, "/token")))
}

pub(crate) const ANY_PORT: &str = "127.0.0.1:0";
pub(crate) const BRIEF: Duration = Duration::from_millis(400);

pub(crate) struct Hosted {
    pub(crate) host: Host,
    pub(crate) engine: Arc<Engine>,
    pub(crate) rig: Rig,
    pub(crate) address: String,
    pub(crate) token: String,
    pub(crate) synced: Reply,
}

impl Hosted {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        Self::over(|_| {})
    }

    pub(crate) fn over(change: impl FnOnce(&mut Config)) -> Result<Self, Box<dyn Error>> {
        let rig = Rig::new()?;
        let far = Arc::new(HttpFar::new(&rig.home));
        Self::waiting(rig, far, DoorWaits::default(), change)
    }

    pub(crate) fn doored() -> Result<Self, Box<dyn Error>> {
        Self::over(|config| config.listen = Some(ANY_PORT.to_owned()))
    }

    pub(crate) fn network(&self) -> Result<String, Box<dyn Error>> {
        Ok(self.host.network().ok_or("no network door")?.to_string())
    }

    pub(crate) fn faring(far: Arc<dyn Far>, change: impl FnOnce(&mut Config)) -> Result<Self, Box<dyn Error>> {
        Self::waiting(Rig::new()?, far, DoorWaits::default(), change)
    }

    pub(crate) fn waiting(
        rig: Rig,
        far: Arc<dyn Far>,
        waits: DoorWaits,
        change: impl FnOnce(&mut Config),
    ) -> Result<Self, Box<dyn Error>> {
        let mut config = rig.notes()?;
        change(&mut config);
        Self::opened(rig, &config, far, waits)
    }

    pub(crate) fn filed(files: &[(&str, &str)]) -> Result<Self, Box<dyn Error>> {
        let rig = Rig::new()?;
        let docs = rig.folder("docs", files)?;
        let far = Arc::new(HttpFar::new(&rig.home));
        Self::opened(rig, &folders(&[("docs", &docs)]), far, DoorWaits::default())
    }

    fn opened(rig: Rig, config: &Config, far: Arc<dyn Far>, waits: DoorWaits) -> Result<Self, Box<dyn Error>> {
        rig.home.write(config)?;
        let engine = rig.engine_with(far)?;
        hosted(rig, engine, waits)
    }

    pub(crate) fn post(&self, path: &str, body: &str) -> Result<Response, Box<dyn Error>> {
        Ok(request(&self.address, path, Some(&self.token), body)?)
    }

    pub(crate) fn value(&self, path: &str, body: &str) -> Result<(u16, Value), Box<dyn Error>> {
        let answer = self.post(path, body)?;
        Ok((answer.status, json(&answer.body)?))
    }
}

pub(crate) fn hosted(rig: Rig, engine: Arc<Engine>, waits: DoorWaits) -> Result<Hosted, Box<dyn Error>> {
    let synced = engine.call(&synced_words())?;
    let host = Host::open_given(&engine, Opened { waits, ..Opened::loopback()? })?;
    let (address, token) = door_of(&rig.home)?;
    Ok(Hosted { host, engine, rig, address, token, synced })
}

pub(crate) struct Given<'a> {
    pub(crate) name: &'a str,
    pub(crate) collections: &'a [&'a str],
    pub(crate) rights: Rights,
    pub(crate) secret: &'a str,
}

pub(crate) fn minted(home: &Home, given: &Given<'_>) -> Result<Minted, Fault> {
    let grant = Grant::new(given.collections.iter().map(|one| (*one).to_owned()).collect(), given.rights)?;
    let mut texts = [given.secret, "salt"].into_iter();
    let mut fresh = || texts.next().map(str::to_owned).ok_or_else(|| Fault::Failed("no text is left".to_owned()));
    tokens::add_from(home, given.name, grant, &mut fresh)
}

pub(crate) fn granted(home: &Home, given: &Given<'_>) -> Result<(), Fault> {
    minted(home, given).map(drop)
}

pub(crate) struct Engines {
    kept: Mutex<Vec<(Arc<Engine>, Host)>>,
}

impl Engines {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self { kept: Mutex::new(Vec::new()) })
    }

    pub(crate) fn starter(self: &Arc<Self>) -> EngineStart {
        let engines = Arc::clone(self);
        Arc::new(move |home: &Home| {
            let engine = Arc::new(Engine::open(home.clone(), options(), Arc::new(HttpFar::new(home)))?);
            let host = Host::open(&engine)?;
            locked(&engines.kept).push((engine, host));
            Ok(())
        })
    }

    pub(crate) fn started(&self) -> usize {
        locked(&self.kept).len()
    }
}

pub(crate) fn caller(home: &Home, engines: &Arc<Engines>) -> Caller {
    Caller::new(home.clone(), engines.starter())
}

pub(crate) fn one_changed() -> SettingsShown {
    let [key, value, default] = ["door.answer_seconds", "20", "50"].map(str::to_owned);
    SettingsShown { file: "home/sift.toml".to_owned(), changed: vec![SettingChanged { key, value, default }] }
}
