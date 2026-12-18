use std::error::Error;
use std::io::Write;
use std::path::{PathBuf, absolute};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::package::Package;
use sift_sched::pool::cores;
use sift_serve::call::Call;
use sift_serve::client::Caller;
use sift_serve::door::token;
use sift_serve::engine::{Engine, Options};
use sift_serve::home::{Config, Home, Remote, Source, named};
use sift_serve::host::Host;
use sift_serve::json::{object, pretty};
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;

const DEADLINE: Duration = Duration::from_millis(100);
const ALONE: Duration = Duration::from_secs(1);
const LOADING: Duration = Duration::from_secs(600);
const RESTING: Duration = Duration::from_secs(3600);

pub(crate) enum Change {
    Add {
        name: String,
        folder: Option<PathBuf>,
        remote: Option<String>,
        token: Option<String>,
        collection: Option<String>,
    },
    Remove {
        name: String,
    },
    Model {
        folder: Option<PathBuf>,
        worker: Option<String>,
        none: bool,
    },
    Door {
        listen: Option<String>,
        off: bool,
    },
}

pub(crate) fn home_folder(given: Option<PathBuf>) -> Result<PathBuf, Box<dyn Error>> {
    let set = std::env::var_os("SIFT4_HOME").filter(|value| !value.is_empty()).map(PathBuf::from);
    let fallback = data_folder().filter(|data| data.is_absolute()).map(|data| data.join("sift4"));
    let folder = given.or(set).or(fallback).ok_or("no home folder is known: give --home or set SIFT4_HOME")?;
    Ok(absolute(folder)?)
}

#[cfg(windows)]
fn data_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(not(windows))]
fn data_folder() -> Option<PathBuf> {
    let shared = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"));
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or(shared)
}

pub(crate) fn options(hosting: bool) -> Result<Options, Box<dyn Error>> {
    let program = std::env::current_exe()?.with_file_name(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    let (deadline, patience) = if hosting { (DEADLINE, Duration::ZERO) } else { (ALONE, LOADING) };
    Ok(Options { program, deadline, patience, threads: cores() })
}

pub(crate) fn changed(home: &Home, change: Change) -> Result<(String, bool), Box<dyn Error>> {
    let shown = match change {
        Change::Remove { name } => return removed(home, &name),
        Change::Model { folder, worker, none } => {
            // The package is opened before the configuration is locked: opening it may take long.
            let package = folder.filter(|_| !none).map(|folder| packaged(home, folder)).transpose()?;
            home.changing(|config| Ok(modelled(config, package, worker)))?
        }
        Change::Add { name, folder, remote, token, collection } => home.changing(|config| {
            added(home, config, &name, (folder, remote, token, collection)).map_err(|error| error.to_string())
        })?,
        Change::Door { listen, off } => {
            home.changing(|config| opened(config, listen.filter(|_| !off)).map_err(|error| error.to_string()))?
        }
    };
    Ok((shown, true))
}

type Given = (Option<PathBuf>, Option<String>, Option<String>, Option<String>);

fn added(home: &Home, config: &mut Config, name: &str, given: Given) -> Result<String, Box<dyn Error>> {
    named(name)?;
    if config.collections.contains_key(name) {
        return Err(format!("a collection `{name}` exists already: remove it first, or pick another name").into());
    }
    if home.stores()?.iter().any(|store| store == name) {
        cleared(home, name)?;
    }
    let source = match given {
        (Some(folder), None, None, None) => {
            let folder = absolute(folder)?;
            Folder::present(&folder)?;
            Folder::apart(&folder, &home.folder)?;
            Source::Folder(folder)
        }
        (None, Some(remote), Some(token), collection) => {
            let address = address(&remote).map(|()| remote)?;
            let collection = collection.unwrap_or_else(|| name.to_owned());
            named(&collection)?;
            Source::Remote(Remote { address, token, collection })
        }
        _ => return Err("give a FOLDER, or --remote HOST:PORT with --token TOKEN".into()),
    };
    let from = match &source {
        Source::Folder(folder) => folder.to_string_lossy().into_owned(),
        Source::Remote(remote) => format!("{} at {}", remote.collection, remote.address),
    };
    config.collections.insert(name.to_owned(), source);
    Ok(object(&[("added", Some(name)), ("source", Some(&from)), ("next", Some(&format!("sift sync {name}")))]))
}

/// Removes a collection from the configuration, then erases its store when no engine holds the home; the store of
/// a collection still named would be lost, so the configuration is written first.
fn removed(home: &Home, name: &str) -> Result<(String, bool), Box<dyn Error>> {
    home.changing(|config| {
        config.collections.remove(name).map(|_| ()).ok_or_else(|| format!("there is no collection `{name}`"))
    })?;
    let erased = match Lock::hold(&home.folder) {
        Err(Failure::Owned(_)) => "when the running engine starts next",
        held => {
            let _lock = held?;
            home.erase(name)?;
            "now"
        }
    };
    Ok((object(&[("removed", Some(name)), ("store_erased", Some(erased))]), true))
}

/// Erases the store a removed collection left, before a new collection takes its name; refused while a running
/// engine holds the home, which still serves the old store.
fn cleared(home: &Home, name: &str) -> Result<(), Box<dyn Error>> {
    match Lock::hold(&home.folder) {
        Err(Failure::Owned(_)) => Err(format!(
            "the store of a collection `{name}` removed earlier is still held by the running engine: run `sift stop` \
             first, or pick another name"
        )
        .into()),
        held => {
            let _lock = held?;
            Ok(home.erase(name)?)
        }
    }
}

/// The model package of a folder, checked: its width tells that it encodes.
fn packaged(home: &Home, folder: PathBuf) -> Result<(PathBuf, u32), Box<dyn Error>> {
    let folder = absolute(folder)?;
    let package = Package::open(home.files.as_ref(), &folder, Deadline::within(home.clock.as_ref(), LOADING))?;
    Ok((folder, package.recipe.width))
}

fn modelled(config: &mut Config, package: Option<(PathBuf, u32)>, worker: Option<String>) -> String {
    let Some((folder, width)) = package else {
        config.model = None;
        config.worker = None;
        return object(&[("model", None)]);
    };
    config.model = Some(folder.clone());
    config.worker = worker;
    let width = width.to_string();
    object(&[("model", Some(&folder.to_string_lossy())), ("width", Some(&width)), ("worker", config.worker.as_deref())])
}

/// Refuses what cannot be a door's address: a host or IP address and a port, as `HOST:PORT`.
fn address(given: &str) -> Result<(), Box<dyn Error>> {
    let port =
        given.rsplit_once(':').filter(|(host, _)| !host.is_empty()).and_then(|(_, port)| port.parse::<u16>().ok());
    port.map(|_| ()).ok_or_else(|| format!("`{given}` is no address: write HOST:PORT, as 127.0.0.1:7461").into())
}

fn opened(config: &mut Config, listen: Option<String>) -> Result<String, Box<dyn Error>> {
    match listen {
        None => {
            config.listen = None;
            config.token = None;
        }
        Some(listen) => {
            address(&listen)?;
            config.listen = Some(listen);
            config.token = Some(config.token.take().map_or_else(token, Ok)?);
        }
    }
    let next = config.listen.is_some().then_some("restart `sift serve` to open it");
    Ok(object(&[("listen", config.listen.as_deref()), ("token", config.token.as_deref()), ("next", next)]))
}

pub(crate) fn served(home: &Home) -> Result<(String, bool), Box<dyn Error>> {
    let engine = Arc::new(Engine::open(home.clone(), options(true)?)?);
    engine.halt.serve();
    let host = Host::open(&engine)?;
    let network = host.network().map_or_else(|| "closed".to_owned(), |address| address.to_string());
    let folder = home.folder.display();
    writeln!(std::io::stderr(), "sift: serving {folder}; network door {network}; stop with `sift stop`").ok();
    while !engine.halt.asked(RESTING) {}
    drop(host);
    Ok((object(&[("stopped", Some(&folder.to_string()))]), true))
}

/// Stops the engine `sift serve` runs for the home, if one runs; never starts one.
pub(crate) fn stopped(home: Home) -> Result<(String, bool), Box<dyn Error>> {
    let folder = home.folder.display().to_string();
    let caller = Caller::new(home, options(false)?);
    Ok(match caller.reach(&Call::Stop)? {
        Some(answered) => (pretty(&answered), true),
        None => (object(&[("stopping", None), ("why", Some(&format!("no engine runs for {folder}")))]), true),
    })
}
