use std::ffi::OsString;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use sift_agent::devices::DriverReader;
use sift_agent::door::{AgentDoor, announce, withdraw};
use sift_agent::greeting::{ENGINE_GREETING, EngineDoor, PackageLocator};
use sift_agent::listening::{LoopbackDoor, TrustedDoor};
use sift_agent::pricing::{CompilersAt, PackagePricer};
use sift_agent::rechecking::ChecksKept;
use sift_agent::serving::{AgentMeans, AgentStay, serve};
use sift_agent::workers::ProgramStarter;
use sift_encode::WorkerFault;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::models::OwnAgent;
use sift_engine::runtimes::{WorkerFolders, worker_folders};
use sift_engine::starter::threaded;
use sift_fetch::https::secure;
use sift_model::checks::CheckRecords;
use sift_model::libraries::routes_provided;
use sift_model::provided::PROVIDED;
use sift_model::supplied::{providers_folder, runtime_library};
use sift_sched::pool::cores;
use sift_serve::agent::holding::{AGENT_TOKEN, FolderClaim, agent_listens, claimed, ended, kept_token};
use sift_serve::agent::joining::reached_or_started;
use sift_serve::agent::parting::Parting;
use sift_serve::agent::shelf::{ShelfMade, package_places};
use sift_start::SEARCH_PATH;
use sift_store::clock::machine_calendar;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_tls::identity::{Presented, Sourced};
use sift_tls::pem::pem;

use crate::arguments::AgentArguments;
use crate::graphics::probers;
use crate::home::{data_folder, home_folder, housed};
use crate::outcome::Outcome;
use crate::words::say;

const AGENT_LOOPBACK: &str = "127.0.0.1:0";
const MODELS_FOLDER: &str = "packages";
const CHECKS_FOLDER: &str = "checks";
const CHECK_TROUBLE: &str = "the records of checked packages could not be kept in order at";
const PARTIAL_AGENT_FOLDER: &str = "name the agent's folder by its whole path, from the root";
const PARTIAL_MODELS_FOLDER: &str = "name the folder of the models' files by its whole path, from the root";
const ALREADY_RUNS: &str = "an agent already runs for this folder: end it with `sift agent --end`, then start this one";
const NO_AGENT_FOLDER: &str = "no folder for sift's agent is known: set SIFT4_AGENT";
const HOME_UNREAD: &str = "the settings of this machine's home could not be read, so the model workers look for ONNX Runtime beside \
     the program, and the models' files go into the agent's own folder: mend them and start the agent again";
const NO_RUNTIME: &str = "no folder of ONNX Runtime is known on this machine: the model workers look for it beside the program, and \
     where it is not there no model loads; `sift setup` on this machine fetches it: end this agent with `sift agent --end` after it and \
     start it again";
const AGENT_REPLACED: &str =
    "this agent takes the place of one that did not listen for other machines, and that one ended";

pub(crate) fn agent_folder() -> Result<PathBuf, Fault> {
    let named = std::env::var_os("SIFT4_AGENT").filter(|value| !value.is_empty()).map(PathBuf::from);
    if let Some(folder) = named {
        let partial = || Fault::refused(format!("SIFT4_AGENT is `{}`: {PARTIAL_AGENT_FOLDER}", folder.display()));
        return if folder.is_absolute() { Ok(folder) } else { Err(partial()) };
    }
    let usual = data_folder().filter(|data| data.is_absolute()).map(|data| data.join("sift4-agent"));
    usual.ok_or_else(|| Fault::refused(NO_AGENT_FOLDER))
}

fn start(home: &Home, folder: &Path) -> Result<(), WorkerFault> {
    let unstarted = |why: String| WorkerFault::Unreachable(format!("sift's agent could not be started: {why}"));
    let program = std::env::current_exe().map_err(|error| unstarted(error.to_string()))?;
    let refused = |fault: Fault| unstarted(fault.to_string());
    let SettledHome { folders: WorkerFolders { runtime, libraries }, packages } =
        read_settled(home).map_err(refused)?;
    packages_folder(packages, folder).map_err(refused)?;
    let mut arguments: Vec<OsString> =
        ["--home".into(), home.folder.clone().into(), "agent".into(), "--folder".into()].into();
    arguments.push(folder.as_os_str().to_owned());
    for (flag, given) in [("--runtime", runtime), ("--libraries", libraries)] {
        if let Some(given) = given {
            arguments.extend([OsString::from(flag), given.into_os_string()]);
        }
    }
    sift_start::start(&program, &arguments).map_err(|fault| unstarted(fault.to_string()))
}

pub(crate) fn own_agent(home: &Home) -> OwnAgent {
    let home = home.clone();
    Arc::new(move || {
        let folder = agent_folder().map_err(|fault| WorkerFault::Unreachable(fault.to_string()))?;
        reached_or_started(&home, &folder, &|| start(&home, &folder))
    })
}

struct ListeningDoor {
    door: TrustedDoor,
    address: String,
}

fn listening_door(arguments: &AgentArguments, home: &Home, folder: &Path) -> Result<Option<ListeningDoor>, Fault> {
    let AgentArguments { listen: Some(address), certificate: Some(certificate), key: Some(key), .. } = arguments else {
        return Ok(None);
    };
    let (files, clock) = (home.files.as_ref(), home.clock.as_ref());
    let (shown, proof) =
        (pem(files, clock, certificate).map_err(Fault::refused)?, pem(files, clock, key).map_err(Fault::refused)?);
    let presented =
        Presented::read(&Sourced { file: certificate, bytes: &shown }, &Sourced { file: key, bytes: &proof })
            .map_err(Fault::refused)?;
    let listener = match TcpListener::bind(address) {
        Ok(listener) => listener,
        Err(error) => {
            let unbound = Fault::failed(format!("the agent cannot listen at {address}: {error}"));
            return Err(if agent_listens(home, folder)? { Fault::refused(ALREADY_RUNS) } else { unbound });
        }
    };
    let bound = listener.local_addr().map_err(Fault::failed)?.to_string();
    let door = TrustedDoor { listener, presented, clock: Arc::clone(&home.clock) };
    Ok(Some(ListeningDoor { door, address: bound }))
}

fn folder_lock(arguments: &AgentArguments, home: &Home, folder: &Path) -> Result<Lock, Fault> {
    let replaced = |parting: &Parting| say(&parting.told_after(AGENT_REPLACED));
    let claim =
        if arguments.listen.is_some() { FolderClaim::Listening { replaced: &replaced } } else { FolderClaim::Quiet };
    claimed(home, folder, &claim)?.ok_or_else(|| Fault::refused(ALREADY_RUNS))
}

fn shelf(home: &Home, folder: PathBuf) -> PackageLocator {
    package_places(ShelfMade {
        home: home.clone(),
        folder,
        entries: PROVIDED,
        dial: Arc::new(secure),
        spawn: threaded(),
        told: Arc::new(|news| say(&news.to_string())),
    })
}

#[derive(Default)]
struct SettledHome {
    folders: WorkerFolders,
    packages: Option<PathBuf>,
}

fn read_settled(home: &Home) -> Result<SettledHome, Fault> {
    Ok(SettledHome { folders: worker_folders(home)?, packages: home.read()?.agent_packages })
}

fn settled(arguments: &AgentArguments, given: Option<PathBuf>) -> SettledHome {
    let read = home_folder(given).and_then(|folder| read_settled(&housed(&folder)));
    let kept = read.unwrap_or_else(|fault| {
        say(&format!("{HOME_UNREAD}: {fault}"));
        SettledHome::default()
    });
    let (runtime, libraries) = (arguments.runtime.clone(), arguments.libraries.clone());
    let WorkerFolders { runtime: known, libraries: lying } = kept.folders;
    let folders = WorkerFolders { runtime: runtime.or(known), libraries: libraries.or(lying) };
    if folders.runtime.is_none() {
        say(NO_RUNTIME);
    }
    SettledHome { folders, ..kept }
}

fn packages_folder(named: Option<PathBuf>, folder: &Path) -> Result<PathBuf, Fault> {
    let place = named.unwrap_or_else(|| folder.join(MODELS_FOLDER));
    if place.is_absolute() {
        return Ok(place);
    }
    Err(Fault::refused(format!("`agent.packages` in sift.toml is `{}`: {PARTIAL_MODELS_FOLDER}", place.display())))
}

fn checks_kept(home: &Home, folder: &Path) -> ChecksKept {
    let told = |place: &Path, failure: &Failure| say(&format!("{CHECK_TROUBLE} {}: {failure}", place.display()));
    let records =
        CheckRecords { folder: folder.join(CHECKS_FOLDER), calendar: machine_calendar(), told: Box::new(told) };
    ChecksKept { records: Arc::new(records), files: Arc::clone(&home.files) }
}

struct AgentMade<'a> {
    home: &'a Home,
    folder: &'a Path,
    arguments: &'a AgentArguments,
    token: &'a str,
}

fn agent_means(made: &AgentMade<'_>, given: Option<PathBuf>) -> Result<AgentMeans, Fault> {
    let AgentMade { home, folder, arguments, token } = *made;
    let program = std::env::current_exe().map_err(Fault::failed)?;
    let SettledHome { folders: WorkerFolders { runtime, libraries }, packages } = settled(arguments, given);
    let packages = packages_folder(packages, folder)?;
    let providers = providers_folder(libraries.as_deref(), runtime.as_deref(), &program);
    let listed = home.files.list(providers)?;
    let routes = routes_provided(&listed);
    let lies = |library: &Path| library.file_name().is_some_and(|own| listed.iter().any(|name| own == name.as_str()));
    let library = runtime_library(libraries.as_deref(), runtime.as_deref(), &program, lies);
    let compilers = CompilersAt::new(library, providers.to_owned());
    Ok(AgentMeans {
        clock: Arc::clone(&home.clock),
        starter: Box::new(ProgramStarter {
            program: program.with_file_name(format!("sift-model{}", std::env::consts::EXE_SUFFIX)),
            runtime,
            libraries,
            checks: Some(folder.join(CHECKS_FOLDER)),
            searched: std::env::var_os(SEARCH_PATH),
            clock: Arc::clone(&home.clock),
        }),
        reader: Box::new(DriverReader::new(probers(), Box::new(sift_start::memory), Arc::clone(&home.clock))),
        pricer: Box::new(PackagePricer {
            files: Arc::clone(&home.files),
            clock: Arc::clone(&home.clock),
            threads: u32::try_from(cores()).unwrap_or(1),
            routes,
            compilers: Arc::new(compilers),
        }),
        token: token.to_owned(),
        lying: shelf(home, packages),
        stays: if arguments.listen.is_some() { AgentStay::Always } else { AgentStay::WhileNeeded },
        spawn: threaded(),
        stop: Arc::new(AtomicBool::new(false)),
        checks: Some(checks_kept(home, folder)),
    })
}

fn listens(listened: &str, folder: &Path) -> String {
    let token = folder.join(AGENT_TOKEN);
    let port = listened.rsplit(':').next().unwrap_or_default();
    format!(
        "the agent listens at {listened}: on another machine `sift setup --agent TOKEN@HOST:{port} --certificate FILE` \
         names it, with this machine's name as HOST, its certificate as FILE and the token that lies in {}",
        token.display()
    )
}

pub(crate) fn serve_agent(arguments: &AgentArguments, given: Option<PathBuf>) -> Result<Outcome, Fault> {
    let folder = arguments.folder.clone().map_or_else(agent_folder, Ok)?;
    let home = housed(&folder);
    if arguments.end {
        return Ok(Outcome::whole(ended(&home, &folder)?.said()));
    }
    let listening = listening_door(arguments, &home, &folder)?;
    let _lock = folder_lock(arguments, &home, &folder)?;
    withdraw(home.files.as_ref(), &folder)?;
    let own = TcpListener::bind(AGENT_LOOPBACK).map_err(Fault::failed)?;
    let address = own.local_addr().map_err(Fault::failed)?.to_string();
    let token = kept_token(&home, &folder)?;
    let means = agent_means(&AgentMade { home: &home, folder: &folder, arguments, token: &token }, given)?;
    let mut doors: Vec<Box<dyn EngineDoor>> =
        vec![Box::new(LoopbackDoor { listener: own, greeting_silence: ENGINE_GREETING })];
    let listened = listening.map(|open| {
        doors.push(Box::new(open.door));
        open.address
    });
    if let Some(shown) = &listened {
        say(&listens(shown, &folder));
    }
    announce(home.files.as_ref(), &folder, &AgentDoor { address, token, listens: listened })?;
    let served = serve(means, doors);
    withdraw(home.files.as_ref(), &folder)?;
    served.map_err(Fault::failed)?;
    Ok(Outcome::whole(String::new()))
}
