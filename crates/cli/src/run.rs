use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_serve::client::Caller;
use sift_serve::wire::printed::shown;
use sift_store::disk::{Disk, SystemClock};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::folder::Folder;

use crate::arguments::{Arguments, Command, Question, Service};
use crate::outcome::Outcome;
use crate::settle::{DEADLINE, change, home_folder, serve, settings, tokens};
use crate::start::starter;
use crate::stop::stop;

pub fn run(arguments: Arguments) -> Result<Outcome, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::from(Arc::clone(&clock)));
    let folder = home_folder(arguments.home)?;
    home_ready(&folder)?;
    let home = Home::new(&folder, files, clock);
    match arguments.command {
        Command::Change(changing) => change(&home, changing),
        Command::Question(question) => ask(home, question),
        Command::Service(service) => provide(home, &service),
        Command::Token(command) => tokens(&home, command),
        Command::Config => settings(&home),
    }
}

fn home_ready(folder: &Path) -> Result<(), Fault> {
    let mut chain: Vec<&Path> = folder.ancestors().collect();
    chain.reverse();
    for at in chain {
        match Folder::present(at) {
            Ok(()) => {}
            Err(Failure::Missing(_)) => return Ok(()),
            Err(Failure::Refused { reason, .. }) if reason == "is a file, not a folder" => {
                return Err(blocked_file(folder, at));
            }
            Err(other) => {
                return Err(Fault::failed(format!("the home folder `{}` cannot be read: {other}", folder.display())));
            }
        }
    }
    Ok(())
}

fn blocked_file(folder: &Path, blocker: &Path) -> Fault {
    if folder == blocker {
        return Fault::refused(format!("`{}` is a file, not a folder: give a folder for the home", folder.display()));
    }
    Fault::refused(format!(
        "`{}` cannot be a folder: `{}` is a file, not a folder: give a folder for the home",
        folder.display(),
        blocker.display()
    ))
}

fn ask(home: Home, question: Question) -> Result<Outcome, Box<dyn Error>> {
    let reply = Caller::new(home, starter()?).call(&Call::from(question))?;
    Ok(Outcome { text: shown(&reply), whole: !reply.faulted() })
}

fn provide(home: Home, service: &Service) -> Result<Outcome, Box<dyn Error>> {
    match service {
        Service::Serve { idle, deadline } => {
            serve(&home, idle.map(Duration::from_secs), deadline.map_or(DEADLINE, Duration::from_millis))
        }
        Service::Stop => stop(&home),
        Service::Mcp => {
            let caller = Arc::new(Caller::new(home, starter()?));
            sift_serve::mcp::serve(&caller, &mut std::io::stdin().lock(), Box::new(std::io::stdout()))?;
            Ok(Outcome::whole(String::new()))
        }
    }
}
