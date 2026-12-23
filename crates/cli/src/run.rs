use std::error::Error;
use std::io::IsTerminal;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::Call;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_fetch::https::secure;
use sift_fetch::progress::{ProgressLines, Screen};
use sift_model::provided::PROVIDED;
use sift_model::supplied::LIBRARIES;
use sift_serve::client::Caller;
use sift_serve::mcp;
use sift_serve::wire::printed::shown;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::files::Files;

use crate::arguments::{Arguments, Command, Question, Service, SetupArguments};
use crate::graphics::{probed, probers};
use crate::home::{PLAIN, home_folder, home_ready, invoked};
use crate::named::Offering;
use crate::outcome::{Outcome, finish};
use crate::settle::{DEADLINE, change, serve, settings, tokens};
use crate::setup::{Console, Surroundings, setup};
use crate::start::starter;
use crate::stop::stop;

#[must_use]
pub fn run(arguments: Arguments) -> bool {
    match home_folder(arguments.home) {
        Ok(folder) => {
            let invoked = invoked(&folder);
            finish(answered(&folder, &invoked, arguments.command), &invoked)
        }
        Err(error) => finish(Err(error), PLAIN),
    }
}

fn answered(folder: &Path, invoked: &str, command: Command) -> Result<Outcome, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::from(Arc::clone(&clock)));
    home_ready(folder)?;
    let home = Home::new(folder, files, clock);
    match command {
        Command::Change(changing) => change(&home, invoked, changing),
        Command::Question(question) => ask(home, question),
        Command::Service(service) => provide(home, invoked, &service),
        Command::Token(command) => tokens(&home, command),
        Command::Config => settings(&home),
        Command::Setup(flags) => establish(&home, invoked, &flags),
    }
}

fn establish(home: &Home, invoked: &str, flags: &SetupArguments) -> Result<Outcome, Box<dyn Error>> {
    let (stdin, stderr) = (std::io::stdin(), std::io::stderr());
    let attended = stdin.is_terminal() && stderr.is_terminal();
    let screen = if stderr.is_terminal() { Screen::Terminal } else { Screen::Pipe };
    let caller = Caller::new(home.clone(), starter()?);
    let console =
        Console { input: &mut stdin.lock(), said: &mut stderr.lock(), told: &mut std::io::stdout(), attended, invoked };
    let mut lines = ProgressLines::new(std::io::stderr(), screen);
    let offering = Offering { entries: PROVIDED, libraries: LIBRARIES, dial: &secure, onlooker: &mut lines };
    let probe = &|| probed(&probers(), home.clock.as_ref());
    let asking = &mut |call: &Call| caller.call(call);
    let whole = setup(&mut Surroundings { home, offering, probe, console, asking }, flags)?;
    Ok(Outcome { whole, ..Outcome::whole(String::new()) })
}

fn ask(home: Home, question: Question) -> Result<Outcome, Box<dyn Error>> {
    let reply = Caller::new(home, starter()?).call(&Call::from(question))?;
    let quoting = matches!(reply, Reply::Answer(_) | Reply::Documents(_));
    Ok(Outcome { text: shown(&reply), whole: !reply.faulted(), quoting })
}

fn provide(home: Home, invoked: &str, service: &Service) -> Result<Outcome, Box<dyn Error>> {
    match service {
        Service::Serve { idle, deadline } => {
            serve(&home, invoked, idle.map(Duration::from_secs), deadline.map_or(DEADLINE, Duration::from_millis))
        }
        Service::Stop => stop(&home),
        Service::Mcp => {
            let caller = Arc::new(Caller::new(home, starter()?));
            mcp::serve(&caller, &mut std::io::stdin().lock(), Box::new(std::io::stdout()), mcp::MCP_DRAIN)?;
            Ok(Outcome::whole(String::new()))
        }
    }
}
