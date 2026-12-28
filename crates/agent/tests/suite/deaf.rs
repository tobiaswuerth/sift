use std::io::{self, Write, pipe};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_agent::greeting::{EngineWires, TOLD_AHEAD, Vicinity};
use sift_agent::machine::MOST_ENGINES;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::stream::{receive, send};
use sift_proto::worker::VERSION;
use sift_testkit::clock::until;
use sift_testkit::latch::Latch;

use crate::piped::{Engine, Knock, Program, Served, TOKEN, served};
use crate::shell::joined_engine;

fn deaf_engine(served: &Served, gate: &Arc<Latch>) -> io::Result<DeafEnds> {
    let (from, mut asks) = pipe()?;
    let (told, to) = pipe()?;
    let hung_up = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&hung_up);
    let wires = EngineWires {
        to: Box::new(HeldWriter { gate: Arc::clone(gate), to }),
        from: Box::new(from),
        hang_up: Box::new(move || flag.store(true, Ordering::SeqCst)),
        settle: Box::new(|| Ok(())),
        caller: Vicinity::Near,
    };
    served.doorway.send(Knock::Arrival(Box::new(move || Ok(wires)))).map_err(|_gone| io::Error::other("gone"))?;
    let join = EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "deaf".to_owned() };
    send(&mut asks, &join)?;
    Ok(DeafEnds { asks, told, hung_up })
}

struct DeafEnds {
    asks: io::PipeWriter,
    told: io::PipeReader,
    hung_up: Arc<AtomicBool>,
}

fn seated_late(served: &Served) -> Option<Engine> {
    let mut late = served.greeted(VERSION, TOKEN).ok()?;
    matches!(late.told(), Some(AgentTold::Joined { .. })).then_some(late)
}

#[test]
fn an_engine_that_reads_nothing_is_parted_and_its_place_is_free_for_another() -> io::Result<()> {
    let served = served(Program::There);
    let gate = Arc::new(Latch::default());
    let mut seated = Vec::new();
    for _ in 1..MOST_ENGINES {
        seated.push(joined_engine(&served)?);
    }
    let DeafEnds { mut asks, mut told, hung_up } = deaf_engine(&served, &gate)?;
    for _ in 0..TOLD_AHEAD.saturating_add(88) {
        send(&mut asks, &EngineAsk::Status)?;
    }
    let late = std::sync::Mutex::new(None);
    until(|| {
        let found = seated_late(&served);
        let free = found.is_some();
        *sift_core::held::locked(&late) = found;
        free
    });
    gate.release();
    let heard = std::iter::from_fn(|| receive::<AgentTold>(&mut told).ok().flatten()).count();
    assert!(heard <= TOLD_AHEAD.saturating_add(1), "{heard}");
    until(|| hung_up.load(Ordering::SeqCst));
    drop((asks, seated));
    let last = sift_core::held::locked(&late).take();
    let last = match last {
        Some(engine) => engine,
        None => joined_engine(&served)?,
    };
    served.close(last, None);
    Ok(())
}

struct HeldWriter {
    gate: Arc<Latch>,
    to: io::PipeWriter,
}

impl Write for HeldWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.gate.closed_after(Duration::from_secs(30));
        self.to.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}
