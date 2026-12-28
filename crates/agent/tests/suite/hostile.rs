use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_agent::door::{AGENT_DOOR, AgentDoor, found};
use sift_core::hash::checksum;
use sift_core::time::{Clock, Deadline};
use sift_proto::agent::{AgentTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::stream::frame;
use sift_proto::worker::{ModelKind, VERSION};
use sift_store::files::Files;
use sift_testkit::clock::{Still, until};
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::piped::{Engine, Program, Served, Settled, TOKEN, served};
use crate::rig::package;

const GREETINGS: u64 = 300;
const DOOR_FILES: u64 = 2_000;
const READ_OF_A_DOOR: usize = 4 << 10;
const UNTRUSTED: &str = "the token is not the agent's";
const UNGREETED: &str = "the caller did not begin with an engine's greeting";
const OTHER_RELEASE: &str = "the engine is of another release of sift than the agent";

struct Hostile {
    bytes: Vec<u8>,
    refusal: &'static str,
}

fn framed(asks: &[EngineAsk]) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for ask in asks {
        frame(&mut bytes, ask)?;
    }
    Ok(bytes)
}

fn wrapped(body: &[u8]) -> Vec<u8> {
    let length = u64::try_from(body.len()).unwrap_or(0);
    [&length.to_le_bytes()[..], &checksum(body).to_le_bytes()[..], body].concat()
}

fn count(seeded: &mut Seeded, bound: u64) -> usize {
    usize::try_from(seeded.below(bound)).unwrap_or(0)
}

fn models_asked() -> [EngineAsk; 2] {
    let text = package(1, ModelKind::Embedding);
    [EngineAsk::Uses { model: 7, package: text, beside: None }, EngineAsk::Sought { models: vec![7] }]
}

fn after_a_join(version: u32, token: String) -> io::Result<Vec<u8>> {
    let join = EngineAsk::Join { version, token, engine: "a stranger".to_owned() };
    let [uses, sought] = models_asked();
    framed(&[join, uses, sought])
}

fn no_join(seeded: &mut Seeded) -> EngineAsk {
    let [uses, sought] = models_asked();
    let mut asks = [
        EngineAsk::Status,
        EngineAsk::Bye,
        EngineAsk::End,
        EngineAsk::Works { busy: true },
        EngineAsk::Withdraw { id: seeded.draw() },
        EngineAsk::Renew { model: 7 },
        uses,
        sought,
    ];
    let at = count(seeded, 8);
    asks.swap(0, at);
    let [chosen, ..] = asks;
    chosen
}

fn drawn(seeded: &mut Seeded) -> io::Result<Hostile> {
    let hostile = |bytes, refusal| Ok(Hostile { bytes, refusal });
    match seeded.below(7) {
        0 => {
            let many = count(seeded, 64);
            hostile(seeded.bytes(many), UNGREETED)
        }
        1 => {
            let whole = after_a_join(VERSION, TOKEN.to_owned())?;
            let head = whole.len().min(16).saturating_add(8);
            let cut = count(seeded, u64::try_from(head).unwrap_or(1));
            hostile(whole.into_iter().take(cut).collect(), UNGREETED)
        }
        2 => {
            let length = seeded.draw() | (1 << 62);
            hostile([length.to_le_bytes(), seeded.draw().to_le_bytes()].concat(), UNGREETED)
        }
        3 => {
            let ask = no_join(seeded);
            hostile(framed(&[ask])?, UNGREETED)
        }
        4 => {
            let words = seeded.below(4);
            let token = format!("{} {}", seeded.words(words), seeded.below(100));
            hostile(after_a_join(VERSION, token)?, UNTRUSTED)
        }
        5 => {
            let version = VERSION.wrapping_add(1).wrapping_add(u32::try_from(seeded.below(1_000)).unwrap_or(0));
            hostile(after_a_join(version, TOKEN.to_owned())?, OTHER_RELEASE)
        }
        _ => {
            let words = seeded.below(200);
            let mut text = seeded.words(words).into_bytes();
            text.insert(0, 0xee);
            hostile(wrapped(&text), UNGREETED)
        }
    }
}

fn assert_refused_and_parted(served: &Served, hostile: &Hostile) -> io::Result<()> {
    let Engine { mut asks, told, hung_up } = served.connect(Settled::Ready)?;
    asks.write_all(&hostile.bytes)?;
    drop(asks);
    let (_kept, spare) = io::pipe()?;
    let mut caller = Engine { asks: spare, told, hung_up };
    let answer = caller.told();
    assert!(
        matches!(&answer, Some(AgentTold::Refused { call: 0, reason }) if reason.starts_with(hostile.refusal)),
        "{answer:?} for {:?}",
        hostile.bytes
    );
    assert_eq!(caller.told(), None);
    until(|| caller.hung_up.load(Ordering::SeqCst));
    Ok(())
}

#[test]
fn hostile_greetings_are_refused_and_the_door_goes_on() -> io::Result<()> {
    let served = served(Program::There);
    let mut seeded = Seeded::new(20_261_227);
    for _ in 0..GREETINGS {
        assert_refused_and_parted(&served, &drawn(&mut seeded)?)?;
    }
    let mut sound = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(sound.told(), Some(AgentTold::Joined { .. })));
    sound.ask(&EngineAsk::Status);
    assert!(matches!(sound.told(), Some(AgentTold::State(MachineState { hostings, .. })) if hostings.is_empty()));
    assert_eq!(served.peers.try_iter().count(), 0);
    served.close(sound, None);
    Ok(())
}

fn door_piece(seeded: &mut Seeded) -> Vec<u8> {
    match seeded.below(9) {
        0 => b"\n".to_vec(),
        1 => b"\r\n".to_vec(),
        2 => b" \t ".to_vec(),
        3 => {
            let many = count(seeded, 12);
            seeded.bytes(many)
        }
        4 => vec![b'a'; READ_OF_A_DOOR.saturating_sub(16).saturating_add(count(seeded, 32))],
        5 => vec![b'z'; count(seeded, 9_000)],
        6 => "\u{a0}\u{e9}\u{2028}".as_bytes().to_vec(),
        _ => seeded.word().as_bytes().to_vec(),
    }
}

fn first_lines(bytes: &[u8]) -> Option<AgentDoor> {
    if bytes.len() > READ_OF_A_DOOR {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.split('\n').map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned);
    let (address, token) = (lines.next()?, lines.next()?);
    Some(AgentDoor { address, token, listens: lines.next() })
}

#[test]
fn hostile_door_files_are_read_or_passed_over() {
    let mut seeded = Seeded::new(4_096);
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let path = Path::new("user").join(AGENT_DOOR);
    let mut answered = 0_u64;
    for _ in 0..DOOR_FILES {
        let pieces = seeded.below(8);
        let bytes: Vec<u8> = (0..pieces).flat_map(|_| door_piece(&mut seeded)).collect();
        let files = Memory::from(Arc::clone(&clock));
        assert_eq!(files.write(&path, &bytes).ok(), Some(()));
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        let door = found(&files, Path::new("user"), deadline).ok();
        assert_eq!(door, Some(first_lines(&bytes)), "{bytes:?}");
        answered = answered.saturating_add(u64::from(door.flatten().is_some()));
    }
    assert!((1..DOOR_FILES).contains(&answered), "{answered}");
}
