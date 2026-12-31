use std::error::Error;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_fetch::board::Board;
use sift_fetch::https::secure;
use sift_model::provided::PROVIDED;
use sift_model::supplied::LIBRARIES;
use sift_serve::client::Caller;
use sift_serve::mcp;
use sift_serve::wire::printed::shown;
use sift_store::clock::SystemClock;

use crate::agent::serve_agent;
use crate::arguments::{Arguments, Command, Question, Service, SetupArguments};
use crate::engines::InstalledMaker;
use crate::graphics::{probed, probers};
use crate::home::{PLAIN, abode, home_folder, home_ready, housed, invoked};
use crate::named::Offering;
use crate::outcome::{Outcome, Telling, finish};
use crate::settle::{beside, change, serve, tokens};
use crate::setup::{Abode, Answers, Console, Premises, Scout, Surroundings, WATCHED_EVERY, setup};
use crate::start::starter;
use crate::stop::stop;
use crate::watching::screen;

#[must_use]
pub fn run(arguments: Arguments) -> bool {
    let Arguments { home, command } = arguments;
    match command {
        Command::Setup(flags) => established(home, &flags),
        Command::Change(changing) => at_home(home, |home, invoked| change(&home, invoked, changing)),
        Command::Question(question) => at_home(home, |home, _| ask(home, question)),
        Command::Service(service) => at_home(home, |home, invoked| provide(home, invoked, &service)),
        Command::Agent(agent) => finish(serve_agent(&agent, home).map_err(Into::into), PLAIN),
        Command::Token(command) => at_home(home, |home, _| tokens(&home, command)),
    }
}

fn led<T>(sought: Result<T, Fault>, act: impl FnOnce(T) -> bool) -> bool {
    match sought {
        Ok(found) => act(found),
        Err(fault) => finish(Err(fault.into()), PLAIN),
    }
}

fn at_home(given: Option<PathBuf>, act: impl FnOnce(Home, &str) -> Result<Outcome, Box<dyn Error>>) -> bool {
    led(home_folder(given), |folder| {
        let invoked = invoked(&folder);
        let acted = home_ready(&folder).map_err(Into::into).and_then(|()| act(housed(&folder), &invoked));
        finish(acted, &invoked)
    })
}

fn established(given: Option<PathBuf>, flags: &SetupArguments) -> bool {
    led(abode(given), |abode| {
        let invoked = if let Abode::Named(folder) = &abode { invoked(folder) } else { PLAIN.to_owned() };
        finish(establish(abode, &invoked, flags), &invoked)
    })
}

fn establish(abode: Abode, invoked: &str, flags: &SetupArguments) -> Result<Outcome, Box<dyn Error>> {
    let (stdin, stderr) = (std::io::stdin(), std::io::stderr());
    let attended = stdin.is_terminal() && stderr.is_terminal();
    let screen = screen(&stderr);
    let (mut lines, mut nowhere) = (std::io::stdout(), std::io::sink());
    let told: &mut dyn Write = if attended && lines.is_terminal() { &mut nowhere } else { &mut lines };
    let (input, said, watched_every) = (&mut stdin.lock(), &mut std::io::stderr(), WATCHED_EVERY);
    let mut console = Console { input, said, told, attended, screen, invoked, watched_every };
    console.open()?;
    let clock = SystemClock::default();
    let probe = &|| probed(&probers(), &clock);
    let scout = &Scout::new(LIBRARIES, probe);
    let premises = Premises { housing: &housed, entries: PROVIDED, scout };
    let answers = &Answers::sought(&mut console, premises, abode, flags)?;
    home_ready(&answers.dwelling().folder)?;
    let home = &housed(&answers.dwelling().folder);
    let caller = Caller::new(home.clone(), starter()?);
    let mut board = Board::new(std::io::stderr(), screen);
    let offering = Offering { entries: PROVIDED, libraries: LIBRARIES, dial: &secure, onlooker: &mut board };
    let asking = &mut |call: &Call| caller.call(call);
    let (searched, worker) = (std::env::var_os("PATH").unwrap_or_default(), beside("sift-model")?);
    let maker = &InstalledMaker { home, searched, worker, clock: &clock };
    let mut around = Surroundings { home, answers, housing: &housed, offering, scout, maker, console, asking };
    let whole = setup(&mut around, flags)?;
    Ok(Outcome { whole, ..Outcome::whole(String::new()) })
}

fn ask(home: Home, question: Question) -> Result<Outcome, Box<dyn Error>> {
    let reply = Caller::new(home, starter()?).call(&Call::from(question))?;
    let quoted = matches!(reply, Reply::Answer(_) | Reply::Documents(_));
    let telling = if quoted { Telling::Quoted } else { Telling::Sifts };
    Ok(Outcome { text: shown(&reply), whole: !reply.faulted(), telling })
}

fn provide(home: Home, invoked: &str, service: &Service) -> Result<Outcome, Box<dyn Error>> {
    match service {
        Service::Serve { idle } => serve(&home, invoked, idle.map(Duration::from_secs)),
        Service::Stop => stop(&home),
        Service::Mcp => {
            let caller = Arc::new(Caller::new(home, starter()?));
            mcp::serve(&caller, &mut std::io::stdin().lock(), Box::new(std::io::stdout()), mcp::MCP_DRAIN)?;
            Ok(Outcome::whole(String::new()))
        }
    }
}
