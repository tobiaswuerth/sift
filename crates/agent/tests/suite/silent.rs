use std::io;
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use sift_agent::greeting::EngineDoor;
use sift_agent::listening::LoopbackDoor;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::stream::{receive, send};
use sift_proto::worker::VERSION;

use crate::piped::{Knock, Program, Served, TOKEN, served};
use crate::shell::{UNGREETED_IN_TIME, joined_engine};

const PATIENCE: Duration = Duration::from_millis(120);
const SILENCE: Duration = Duration::from_millis(360);
const A_WHILE: Duration = Duration::from_secs(8);

fn joining() -> EngineAsk {
    EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "the silent one".to_owned() }
}

fn caller_that_said(served: &Served, first: &[EngineAsk]) -> io::Result<TcpStream> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let mut caller = TcpStream::connect(listener.local_addr()?)?;
    caller.set_nodelay(true)?;
    caller.set_read_timeout(Some(A_WHILE))?;
    for ask in first {
        send(&mut caller, ask)?;
    }
    let arriving = LoopbackDoor { listener, greeting_silence: PATIENCE }.arrived()?;
    served.doorway.send(Knock::Arrival(arriving)).map_err(|_gone| io::Error::other("the agent is gone"))?;
    Ok(caller)
}

#[test]
fn an_engine_that_stays_silent_after_its_greeting_for_longer_than_the_greeting_may_take_is_still_heard()
-> io::Result<()> {
    let served = served(Program::There);
    let mut caller = caller_that_said(&served, &[joining()])?;
    assert!(matches!(receive::<AgentTold>(&mut caller)?, Some(AgentTold::Joined { .. })));
    caller.set_read_timeout(Some(SILENCE))?;
    assert_eq!(receive::<AgentTold>(&mut caller).ok(), None);
    caller.set_read_timeout(Some(A_WHILE))?;
    send(&mut caller, &EngineAsk::Status)?;
    assert!(matches!(receive::<AgentTold>(&mut caller)?, Some(AgentTold::State(_))));
    drop(caller);
    let engine = joined_engine(&served)?;
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_caller_that_does_not_greet_in_time_is_told_so_and_hung_up_on() -> io::Result<()> {
    let served = served(Program::There);
    let mut caller = caller_that_said(&served, &[])?;
    let refused = AgentTold::Refused { call: 0, reason: UNGREETED_IN_TIME.to_owned() };
    assert_eq!(receive::<AgentTold>(&mut caller)?, Some(refused));
    assert_eq!(receive::<AgentTold>(&mut caller)?, None);
    let engine = joined_engine(&served)?;
    served.close(engine, None);
    Ok(())
}

#[test]
fn an_agent_that_ends_lets_go_of_an_engine_that_is_frozen_with_its_link_open() -> io::Result<()> {
    let served = served(Program::There);
    let mut frozen = caller_that_said(&served, &[joining()])?;
    assert!(matches!(receive::<AgentTold>(&mut frozen)?, Some(AgentTold::Joined { .. })));
    let engine = joined_engine(&served)?;
    served.close(engine, None);
    assert_eq!(receive::<AgentTold>(&mut frozen)?, None);
    Ok(())
}
