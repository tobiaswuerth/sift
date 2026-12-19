use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::Call;
use sift_engine::home::Home;
use sift_serve::client::Caller;
use sift_serve::wire::printed::shown;
use sift_store::disk::{Disk, SystemClock};
use sift_store::files::Files;

use crate::arguments::{Arguments, Command, Question, Service};
use crate::outcome::Outcome;
use crate::settle::{DEADLINE, change, home_folder, serve, stop};
use crate::start::starter;

pub fn run(arguments: Arguments) -> Result<Outcome, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::new(Arc::clone(&clock)));
    let home = Home::new(&home_folder(arguments.home)?, files, clock);
    match arguments.command {
        Command::Change(changing) => change(&home, changing),
        Command::Question(question) => ask(home, question),
        Command::Service(service) => provide(home, &service),
    }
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
        Service::Stop => stop(home),
        Service::Mcp => {
            let caller = Arc::new(Caller::new(home, starter()?));
            sift_serve::mcp::serve(&caller, &mut std::io::stdin().lock(), Box::new(std::io::stdout()))?;
            Ok(Outcome::whole(String::new()))
        }
    }
}
