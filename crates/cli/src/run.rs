use std::error::Error;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anstyle_query::windows::enable_ansi_colors;
use anstyle_query::{no_color, term_supports_color};
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_fetch::board::Board;
use sift_fetch::https::secure;
use sift_fetch::screen::Screen;
use sift_model::provided::PROVIDED;
use sift_model::supplied::LIBRARIES;
use sift_serve::client::Caller;
use sift_serve::mcp;
use sift_serve::wire::printed::shown;

use crate::arguments::{Arguments, Command, Question, Service, SetupArguments};
use crate::graphics::{probed, probers};
use crate::home::{PLAIN, abode, home_folder, home_ready, housed, invoked};
use crate::named::Offering;
use crate::outcome::{Outcome, Telling, finish};
use crate::settle::{DEADLINE, change, serve, settings, tokens};
use crate::setup::{Abode, Console, Dwelling, Surroundings, WATCHED_EVERY, setup};
use crate::start::starter;
use crate::stop::stop;

#[must_use]
pub fn run(arguments: Arguments) -> bool {
    let Arguments { home, command } = arguments;
    match command {
        Command::Setup(flags) => established(home, &flags),
        Command::Change(changing) => at_home(home, |home, invoked| change(&home, invoked, changing)),
        Command::Question(question) => at_home(home, |home, _| ask(home, question)),
        Command::Service(service) => at_home(home, |home, invoked| provide(home, invoked, &service)),
        Command::Token(command) => at_home(home, |home, _| tokens(&home, command)),
        Command::Config => at_home(home, |home, _| settings(&home)),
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

fn screen(shown: &impl IsTerminal) -> Screen {
    let drawing = term_supports_color() && enable_ansi_colors().unwrap_or(true);
    let drawn = if no_color() { Screen::Drawn } else { Screen::Coloured };
    if shown.is_terminal() && drawing { drawn } else { Screen::Lines }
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
    let dwelling = Dwelling::sought(&mut console, &housed, abode, flags)?;
    home_ready(&dwelling.folder)?;
    let home = &housed(&dwelling.folder);
    let caller = Caller::new(home.clone(), starter()?);
    let mut board = Board::new(std::io::stderr(), screen);
    let offering = Offering { entries: PROVIDED, libraries: LIBRARIES, dial: &secure, onlooker: &mut board };
    let probe = &|| probed(&probers(), home.clock.as_ref());
    let asking = &mut |call: &Call| caller.call(call);
    let mut around = Surroundings { home, dwelling: &dwelling, housing: &housed, offering, probe, console, asking };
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
