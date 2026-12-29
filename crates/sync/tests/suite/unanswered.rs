use std::io::{PipeReader, PipeWriter, pipe};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_encode::models::ModelAt;
use sift_encode::{
    AgentPlace, AgentSite, Agents, AgentsMade, Encoder, JOIN_WAIT, ModelTold, ModelUsed, Reached, Starting, Wires,
    WorkerFault,
};
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::{AnswerWork, CallWork, ModelAnswer, ModelCall};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelFacts, ModelKind, VERSION};
use sift_sync::Plan;
use sift_testkit::clock::Still;
use sift_testkit::encoder::at_hand;
use sift_testkit::kit::Kit;
use sift_testkit::tiny::row_words;

use crate::support::{plan, put, run, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const HANG: Duration = Duration::from_secs(8);
const EVERY: Duration = Duration::from_millis(1);
const DOCUMENTS: usize = 100;
const WIDTH: u32 = 3;

struct AgentSide {
    calls: Receiver<ModelCall>,
    said: PipeWriter,
}

impl AgentSide {
    fn answer(&mut self, call: &ModelCall) -> Tested {
        let CallWork::Encode { rows } = &call.work else { return Err("another kind of work".into()) };
        let values = rows.iter().flat_map(|_| [1.0, 0.0, 0.0]).collect();
        let work = AnswerWork::Vectors { width: WIDTH, values };
        send(&mut self.said, &AgentTold::Answer(ModelAnswer { id: call.head.id, micros: 1, work }))?;
        Ok(())
    }
}

fn greeting() -> [AgentTold; 2] {
    let package = ContentHash::of(b"a fictional model");
    let facts = ModelFacts { package, width: WIDTH, longest: 4096, most_rows: 1, sizes: vec![1 << 30], held: 0 };
    let joined = AgentTold::Joined { version: VERSION, devices: Vec::new() };
    [joined, AgentTold::Facts { model: 1, facts, size: 1 << 30, ahead: 4 }]
}

fn heard_by_the_agent(mut heard: PipeReader, calls: &mpsc::Sender<ModelCall>) {
    while let Ok(Some(asked)) = receive::<EngineAsk>(&mut heard) {
        if let EngineAsk::Call(call) = asked {
            drop(calls.send(call));
        }
    }
}

fn agent() -> Result<(AgentSite, AgentSide), Box<dyn std::error::Error>> {
    let (heard, to) = pipe()?;
    let (from, mut said) = pipe()?;
    for told in greeting() {
        send(&mut said, &told)?;
    }
    let (calling, calls) = mpsc::channel();
    std::thread::spawn(move || heard_by_the_agent(heard, &calling));
    let wires = Mutex::new(Some(Wires { to: Box::new(to), from: Box::new(from), hang_up: Box::new(|| {}) }));
    let join = move || {
        let wires = locked(&wires).take().ok_or_else(|| WorkerFault::Ended("the agent is taken".to_owned()))?;
        Ok(Reached { wires, token: "s3cret".to_owned() })
    };
    Ok((
        AgentSite { name: "desk".to_owned(), place: AgentPlace::Here, join: Box::new(join) },
        AgentSide { calls, said },
    ))
}

fn linked(folder: &std::path::Path, site: AgentSite) -> Result<Arc<dyn Encoder>, Box<dyn std::error::Error>> {
    let kind = ModelKind::Embedding;
    let package = PackageAt { hash: ContentHash::of(b"models/m"), kind, folder: "models/m".to_owned() };
    let starting: Starting = Arc::new(|name, task| std::thread::Builder::new().name(name).spawn(task).map(drop));
    let agents = Agents::new(AgentsMade {
        sites: vec![site],
        uses: vec![ModelUsed { package, beside: None }],
        engine: "engine.example".to_owned(),
        clock: Arc::new(Still::default()),
        starting,
        join_wait: JOIN_WAIT,
    });
    let told = ModelTold { package: ContentHash::of(b"a fictional model"), width: WIDTH, longest: 4096 };
    Ok(Arc::new(ModelAt::new(agents, 1, told).doing(row_words(folder)?)))
}

fn all_but_the_first(side: &mut AgentSide) -> Result<ModelCall, Box<dyn std::error::Error>> {
    let first = side.calls.recv_timeout(HANG)?;
    for _ in 1..DOCUMENTS {
        let call = side.calls.recv_timeout(HANG)?;
        side.answer(&call)?;
    }
    Ok(first)
}

#[test]
fn an_answered_call_is_settled_and_the_pass_goes_on_while_the_oldest_still_waits() -> Tested {
    let folder = tempfile::tempdir()?;
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let (site, mut answering) = agent()?;
    let encoder = linked(folder.path(), site)?;
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(DOCUMENTS, EVERY) };
    let report = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let running = scope.spawn(|| run(&kit, asked));
        let served = all_but_the_first(&mut answering).and_then(|first| answering.answer(&first));
        if served.is_err() {
            drop(answering);
        }
        let report = running.join().map_err(|_broke| "the sync broke")?;
        served?;
        Ok(report?)
    })?;
    assert_eq!((report.encoded, vectors(&kit)), (100, 100));
    Ok(())
}
