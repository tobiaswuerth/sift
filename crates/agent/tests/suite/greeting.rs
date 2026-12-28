use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_agent::machine::MOST_ENGINES;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::stream::receive;
use sift_proto::worker::VERSION;
use sift_testkit::clock::until;

use crate::piped::{Engine, Knock, Program, Served, Settled, TOKEN, served};

const UNGREETED: &str = "the caller did not begin with an engine's greeting: use the same sift on both ends";
const UNSETTLED: &str = "the link to the engine could not be made ready";
const ASK_UNREAD: &str = "what the engine sent could not be read: use the same sift on both ends";
const UNREADABLE: [u8; 8] = [0xff; 8];

fn unreadable_as() -> String {
    receive::<EngineAsk>(&mut &UNREADABLE[..]).err().map_or_else(String::new, |error| error.to_string())
}

fn assert_told_then_hung_up(served: Served, mut engine: Engine, reason: String) {
    assert_eq!(engine.told(), Some(AgentTold::Refused { call: 0, reason }));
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
    assert_told_then_hung_up(served, Engine { asks: spare, told, hung_up }, reason);
    Ok(())
}

#[test]
fn a_caller_that_asks_something_before_joining_is_told_it_did_not_greet() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.connect(Settled::Ready)?;
    engine.ask(&EngineAsk::Status);
    assert_told_then_hung_up(served, engine, UNGREETED.to_owned());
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
    assert_told_then_hung_up(served, engine, format!("{UNSETTLED}: no such option"));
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
fn an_engine_that_sends_what_cannot_be_read_is_told_why_and_hung_up_on() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    let Engine { mut asks, told, hung_up } = engine;
    asks.write_all(&UNREADABLE)?;
    drop(asks);
    let (_kept, spare) = io::pipe()?;
    let reason = format!("{ASK_UNREAD}: {}", unreadable_as());
    assert_told_then_hung_up(served, Engine { asks: spare, told, hung_up }, reason);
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
