use std::error::Error;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use sift_core::time::Clock;
use sift_serve::call::{Call, Syncing, Wait};
use sift_serve::engine::Engine;
use sift_serve::home::{Config, Home, Source};
use sift_serve::host::Host;
use sift_serve::reply::{Reply, Synced};
use sift_store::disk::{Disk, SystemClock};
use sift_testkit::wire::{Response, request};

use crate::common::{door_of, json, options};

pub(crate) const DOC: &str =
    "# Top\n\nintro text\n\n## Alpha\n\nalpha body\n\n### Deep\n\ndeep body\n\n## Beta\n\nbeta Caf\u{e9} body\n";

pub(crate) fn home_in(folder: &std::path::Path) -> Home {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    Home::new(folder, Arc::new(Disk::new(Arc::clone(&clock))), clock)
}

/// A collection `docs` of the given files, synced, behind a host.
pub(crate) struct Filed {
    _host: Host,
    _engine: Arc<Engine>,
    _dir: tempfile::TempDir,
    pub(crate) synced: Vec<Synced>,
    address: String,
    token: String,
}

impl Filed {
    pub(crate) fn new(files: &[(&str, &str)]) -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let data = dir.path().join("data");
        fs::create_dir_all(&data)?;
        for (path, text) in files {
            let place = data.join(path);
            if let Some(parent) = place.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(place, text)?;
        }
        let home = home_in(&dir.path().join("home"));
        let mut config = Config::default();
        config.collections.insert("docs".to_owned(), Source::Folder(data));
        home.write(&config)?;
        let engine = Arc::new(Engine::open(home.clone(), options())?);
        let syncing = Syncing { collections: Vec::new(), wait: Wait::Words, patience: Duration::from_secs(30) };
        let Reply::Synced(synced) = engine.call(&Call::Sync(syncing))? else { return Err("no sync reply".into()) };
        let host = Host::open(&engine)?;
        let (address, token) = door_of(&home)?;
        Ok(Self { _host: host, _engine: engine, _dir: dir, synced, address, token })
    }

    pub(crate) fn post(&self, path: &str, body: &str) -> std::io::Result<Response> {
        request(&self.address, path, Some(&self.token), body)
    }

    pub(crate) fn value(&self, path: &str, body: &str) -> Result<(u16, Value), Box<dyn Error>> {
        let answer = self.post(path, body)?;
        Ok((answer.status, json(&answer.body)?))
    }
}
