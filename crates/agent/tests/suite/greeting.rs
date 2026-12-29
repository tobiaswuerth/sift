use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_agent::machine::MOST_ENGINES;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::stream::{receive, send};
use sift_proto::worker::VERSION;
use sift_testkit::clock::until;

use crate::piped::{Engine, Knock, Program, Served, Settled, TOKEN, served};
use crate::shell::knocked;

const UNGREETED: &str = "the caller did not begin with an engine's greeting: use the same sift on both ends";
const UNSETTLED: &str = "the link to the engine could not be made ready";
const ASK_UNREAD: &str = "what the engine sent could not be read: use the same sift on both ends";
const UNREADABLE: [u8; 8] = [0xff; 8];
const LINK_LOST: &str = "the connection to the engine was lost";

fn unreadable_as() -> String {
    receive::<EngineAsk>(&mut &UNREADABLE[..]).err().map_or_else(String::new, |error| error.to_string())
}

fn assert_refused_then_hung_up(served: Served, engine: Engine, reason: String) {
    assert_told_then_hung_up(served, engine, AgentTold::Refused { call: 0, reason });
}

fn assert_told_then_hung_up(served: Served, mut engine: Engine, told: AgentTold) {
    assert_eq!(engine.told(), Some(told));
    assert_eq!(engine.told(), None);
    until(|| engine.hung_up.load(Ordering::SeqCst));
    served.close(engine, None);
}

fn assert_caller_told(sent: &[u8], reason: String) -> io::Result<()> {
    let served = served(Program::There);
    let Engine { mut asks, told, hung_up } = served.connect(Settled::Ready)?;
    asks.write_all(sent)?;
    drop(asks);
    let (_kept, spare) = io::pipe()?;
    assert_refused_then_hung_up(served, Engine { asks: spare, told, hung_up }, reason);
    Ok(())
}

#[test]
fn a_caller_that_asks_something_before_joining_is_told_it_did_not_greet() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.connect(Settled::Ready)?;
    engine.ask(&EngineAsk::Status);
    assert_refused_then_hung_up(served, engine, UNGREETED.to_owned());
    Ok(())
}

#[test]
fn a_caller_that_says_nothing_is_told_it_did_not_greet() -> io::Result<()> {
    assert_caller_told(&[], UNGREETED.to_owned())
}

#[test]
fn a_caller_whose_greeting_cannot_be_read_is_told_why() -> io::Result<()> {
    assert_caller_told(&UNREADABLE, format!("{UNGREETED}: {}", unreadable_as()))
}

#[test]
fn an_engine_whose_link_cannot_be_settled_after_its_greeting_is_told_why() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.connect(Settled::Broken)?;
    engine.ask(&EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "the test".to_owned() });
    let reason = format!("{UNSETTLED}: no such option");
    assert_told_then_hung_up(served, engine, AgentTold::NotNow { call: 0, reason });
    Ok(())
}

#[test]
fn engines_that_drop_their_links_without_a_bye_free_their_places() -> io::Result<()> {
    let served = served(Program::There);
    let mut seated = Vec::new();
    for _ in 0..MOST_ENGINES {
        let mut engine = served.greeted(VERSION, TOKEN)?;
        assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
        seated.push(engine);
    }
    let parted: Vec<_> = seated.iter().map(|engine| Arc::clone(&engine.hung_up)).collect();
    drop(seated);
    until(|| parted.iter().all(|flag| flag.load(Ordering::SeqCst)));
    let mut late = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(late.told(), Some(AgentTold::Joined { .. })));
    served.close(late, None);
    Ok(())
}

#[test]
fn a_door_that_fails_once_rests_and_goes_on_to_the_next_caller() -> io::Result<()> {
    let served = served(Program::There);
    served.doorway.send(Knock::Unheard).map_err(|_gone| io::Error::other("the agent is gone"))?;
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    assert_eq!(served.door_rests.load(Ordering::SeqCst), 1);
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_greeting_that_fails_ends_only_that_caller() -> io::Result<()> {
    let served = served(Program::There);
    let failing = Knock::Arrival(Box::new(|| Err(io::Error::other("the handshake broke"))));
    served.doorway.send(failing).map_err(|_gone| io::Error::other("the agent is gone"))?;
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    assert_eq!(served.door_rests.load(Ordering::SeqCst), 0);
    served.close(engine, None);
    Ok(())
}

fn assert_joined_engine_told(sent: &[u8], reason: String) -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    let Engine { mut asks, told, hung_up } = engine;
    asks.write_all(sent)?;
    drop(asks);
    let (_kept, spare) = io::pipe()?;
    assert_refused_then_hung_up(served, Engine { asks: spare, told, hung_up }, reason);
    Ok(())
}

#[test]
fn an_engine_that_sends_what_cannot_be_read_is_told_why_and_hung_up_on() -> io::Result<()> {
    let announced = receive::<EngineAsk>(&mut &[0xff_u8; 16][..]).err().ok_or(io::ErrorKind::Other)?;
    assert_eq!(announced.kind(), io::ErrorKind::InvalidData);
    assert_joined_engine_told(&[0xff; 16], format!("{ASK_UNREAD}: {announced}"))
}

#[test]
fn an_engine_that_ends_in_the_middle_of_a_message_is_told_as_a_lost_connection() -> io::Result<()> {
    assert_joined_engine_told(&UNREADABLE, format!("{LINK_LOST}: {}", unreadable_as()))
}

struct BreakingOff(io::ErrorKind);

impl Read for BreakingOff {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(self.0.into())
    }
}

fn assert_told_of(kind: io::ErrorKind, words: &str) -> io::Result<()> {
    let served = served(Program::There);
    let mut joining = Vec::new();
    let join = EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "the test".to_owned() };
    send(&mut joining, &join)?;
    let (mut told, hung_up) = knocked(&served, Box::new(io::Cursor::new(joining).chain(BreakingOff(kind))))?;
    assert!(matches!(receive::<AgentTold>(&mut told)?, Some(AgentTold::Joined { .. })));
    let (_kept, spare) = io::pipe()?;
    let reason = format!("{words}: {}", io::Error::from(kind));
    assert_refused_then_hung_up(served, Engine { asks: spare, told, hung_up }, reason);
    Ok(())
}

#[test]
fn an_engine_whose_connection_breaks_off_is_told_as_a_lost_connection_with_its_cause() -> io::Result<()> {
    for kind in [io::ErrorKind::ConnectionReset, io::ErrorKind::ConnectionAborted, io::ErrorKind::BrokenPipe] {
        assert_told_of(kind, LINK_LOST)?;
    }
    Ok(())
}

#[test]
fn an_engine_whose_link_could_not_open_what_arrived_is_told_as_unread() -> io::Result<()> {
    assert_told_of(io::ErrorKind::Other, ASK_UNREAD)
}
