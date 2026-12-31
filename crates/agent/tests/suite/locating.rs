use std::io;
use std::sync::Arc;

use sift_agent::greeting::{FilesNews, PackageLocator};
use sift_agent::machine::FilesArrived;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{VERSION, WorkerOrder};
use sift_testkit::latch::Latch;
use sift_testkit::machine::FakePricer;

use crate::piped::{Engine, Served, Setting, TOKEN, package_used, served_as, usual};
use crate::rig::{GIB, Lane, call, rows};

const UNABLE: &str = "the model cannot be loaded on any device of this agent";
const NO_FILES: &str = "the agent holds no files of that model, and it is none that sift provides: put its folder, \
     named by its hash, into the agent's folder of models' files, then end the agent on its machine with \
     `sift agent --end` and start it again";
const UNFETCHED: &str = "the model's files could not be fetched to the agent's machine: the server is down; end the \
     engine with `sift stop`, and its next call has them fetched anew";
const LONG: std::time::Duration = std::time::Duration::from_secs(30);

fn located_by(lying: PackageLocator) -> io::Result<(Served, Engine)> {
    located_in(Setting { lying, ..usual() })
}

fn located_in(setting: Setting) -> io::Result<(Served, Engine)> {
    let served = served_as(setting);
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    Ok((served, engine))
}

#[test]
fn files_that_come_while_the_engine_is_joined_are_loaded_once_they_are_brought() -> io::Result<()> {
    let arrived = Arc::new(Latch::default());
    let awaited = Arc::clone(&arrived);
    let lying: PackageLocator = Arc::new(move |_caller, told, files| {
        files(FilesNews::Coming { package: told.hash, folder: told.folder.clone() });
        files(FilesNews::Arriving { package: told.hash, arrived: FilesArrived { held: GIB, length: 4 * GIB } });
        let (package, latch) = (told.hash, Arc::clone(&awaited));
        std::thread::spawn(move || {
            latch.closed_after(LONG);
            files(FilesNews::Brought { package, failed: None });
        });
        Some(told)
    });
    let (served, mut engine) = located_by(lying)?;
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    engine.ask(&EngineAsk::Status);
    let Some(AgentTold::State(state)) = engine.told() else { return Err(io::Error::other("no state")) };
    let told: Vec<_> = state.hostings.iter().map(|hosting| (hosting.stands, hosting.why.as_str())).collect();
    let coming = "its files are being fetched to the agent's machine: 25 % of 4.3 GB are here";
    assert_eq!(told, [(HostingStands::Fetching, coming)]);
    arrived.release();
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    assert_eq!(worker.order(), Some(WorkerOrder::Hello { version: VERSION }));
    assert!(matches!(worker.order(), Some(WorkerOrder::Load(load)) if load.package == package_used().folder));
    served.close(engine, Some(worker));
    Ok(())
}

#[test]
fn a_fetch_that_ends_before_its_model_is_named_is_told_with_why_it_failed() -> io::Result<()> {
    let lying: PackageLocator = Arc::new(|_caller, told, files| {
        files(FilesNews::Coming { package: told.hash, folder: told.folder.clone() });
        files(FilesNews::Brought { package: told.hash, failed: Some("the server is down".to_owned()) });
        Some(told)
    });
    let nothing_there = FakePricer { refused: Some("no graph".to_owned()), ..FakePricer::default() };
    let (served, mut engine) = located_in(Setting { lying, pricer: Box::new(nothing_there), ..usual() })?;
    let reason = format!("{UNABLE}: {UNFETCHED}");
    assert_eq!(engine.told(), Some(AgentTold::Unable { call: 0, model: 7, reason }));
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_package_that_the_agent_has_no_files_of_is_told_with_what_to_do() -> io::Result<()> {
    let (served, mut engine) = located_by(Arc::new(|_caller, _told, _files| None))?;
    let reason = format!("{UNABLE}: {NO_FILES}");
    assert_eq!(engine.told(), Some(AgentTold::Unable { call: 0, model: 7, reason }));
    served.close(engine, None);
    Ok(())
}
