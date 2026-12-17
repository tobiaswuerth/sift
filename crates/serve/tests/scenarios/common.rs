use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use sift_core::time::Clock;
use sift_search::answer::Answer;
use sift_serve::call::{Call, Reading, Searched, Shape, Syncing, Wait};
use sift_serve::door::DOOR;
use sift_serve::engine::{Engine, Options};
use sift_serve::home::{Config, Home, Source};
use sift_serve::host::Host;
use sift_serve::reply::{Described, Documents, Reply, Status, Synced};
use sift_store::disk::{Disk, SystemClock};
use sift_store::failure::Failure;
use sift_testkit::kit::{MFA, VPN};
use sift_testkit::wire::{Response, request};

pub(crate) type Tested = Result<(), Box<dyn Error>>;

/// A temporary folder holding homes and the folders they index.
pub(crate) struct Site {
    pub(crate) dir: tempfile::TempDir,
}

impl Site {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        Ok(Self { dir: tempfile::tempdir()? })
    }

    pub(crate) fn home(&self, name: &str) -> Home {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
        Home::new(&self.dir.path().join(name), Arc::new(Disk::new(Arc::clone(&clock))), clock)
    }

    /// A folder of documents named `name`, holding the given files.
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

    /// Two folders of notes, `alpha` and `beta`, both mentioning the wireguard client.
    pub(crate) fn notes(&self) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
        let alpha = self.folder("alpha", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
        let beta = self.folder("beta", &[("keys/rotate.txt", "The wireguard keys rotate every quarter.")])?;
        Ok((alpha, beta))
    }
}

pub(crate) fn options() -> Options {
    let program = PathBuf::from("a-worker-program-that-does-not-exist");
    Options { program, deadline: Duration::from_secs(30), patience: Duration::from_secs(5), threads: 2 }
}

pub(crate) fn folders(pairs: &[(&str, &Path)]) -> Config {
    let mut config = Config::default();
    for (name, folder) in pairs {
        config.collections.insert((*name).to_owned(), Source::Folder(folder.to_path_buf()));
    }
    config
}

pub(crate) fn opened(home: &Home) -> Result<Arc<Engine>, Failure> {
    Engine::open(home.clone(), options()).map(Arc::new)
}

/// An engine over a home that holds the given folders as collections.
pub(crate) fn engine_over(home: &Home, pairs: &[(&str, &Path)]) -> Result<Arc<Engine>, Box<dyn Error>> {
    home.write(&folders(pairs))?;
    Ok(opened(home)?)
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

pub(crate) fn sync(engine: &Engine, collections: &[&str], wait: Wait) -> Result<Vec<Synced>, String> {
    let syncing = Syncing { collections: names(collections), wait, patience: Duration::from_secs(30) };
    match engine.call(&Call::Sync(syncing))? {
        Reply::Synced(synced) => Ok(synced),
        other => Err(format!("a sync was answered with {other:?}")),
    }
}

pub(crate) fn search(engine: &Engine, queries: &[&str], collections: &[&str], size: usize) -> Result<Answer, String> {
    let searched =
        Searched { queries: names(queries), filter: None, collections: names(collections), size, deadline: None };
    match engine.call(&Call::Search(searched))? {
        Reply::Answer(answer) => Ok(answer),
        other => Err(format!("a search was answered with {other:?}")),
    }
}

pub(crate) fn read(engine: &Engine, pointers: &[&str], size: usize) -> Result<Documents, String> {
    match engine.call(&Call::Read(Reading { pointers: names(pointers), size, shape: Shape::Lines }))? {
        Reply::Documents(documents) => Ok(documents),
        other => Err(format!("a read was answered with {other:?}")),
    }
}

pub(crate) fn listed(engine: &Engine) -> Result<Vec<Described>, String> {
    match engine.call(&Call::Collections)? {
        Reply::Collections(listed) => Ok(listed),
        other => Err(format!("collections were answered with {other:?}")),
    }
}

pub(crate) fn status(engine: &Engine) -> Result<Status, String> {
    match engine.call(&Call::Status)? {
        Reply::Status(status) => Ok(*status),
        other => Err(format!("status was answered with {other:?}")),
    }
}

pub(crate) fn places(answer: &Answer) -> Vec<String> {
    answer.hits.iter().map(|hit| hit.at.clone()).collect()
}

pub(crate) fn json(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(bytes)
}

/// The text at `pointer` of a JSON value, or an empty text.
pub(crate) fn at(value: &Value, pointer: &str) -> String {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// The address and token a running host wrote into the door file of a home.
pub(crate) fn door_of(home: &Home) -> Result<(String, String), Box<dyn Error>> {
    let bytes = home.get(DOOR)?.ok_or("the door file is missing")?;
    let door = json(&bytes)?;
    Ok((at(&door, "/address"), at(&door, "/token")))
}

/// An engine over `alpha` and `beta`, synced, behind a host.
pub(crate) struct Hosted {
    pub(crate) host: Host,
    pub(crate) engine: Arc<Engine>,
    pub(crate) home: Home,
    pub(crate) address: String,
    pub(crate) token: String,
    pub(crate) site: Site,
}

impl Hosted {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        Self::over(|_| {})
    }

    /// As `new`, with the config changed by `change` before the engine opens.
    pub(crate) fn over(change: impl FnOnce(&mut Config)) -> Result<Self, Box<dyn Error>> {
        let site = Site::new()?;
        let (alpha, beta) = site.notes()?;
        let home = site.home("home");
        let mut config = folders(&[("alpha", &alpha), ("beta", &beta)]);
        change(&mut config);
        home.write(&config)?;
        let engine = opened(&home)?;
        sync(&engine, &[], Wait::Words)?;
        let host = Host::open(&engine)?;
        let (address, token) = door_of(&home)?;
        Ok(Self { host, engine, home, address, token, site })
    }

    /// A POST of `body` to the local door with its own token.
    pub(crate) fn post(&self, path: &str, body: &str) -> io::Result<Response> {
        request(&self.address, path, Some(&self.token), body)
    }
}
