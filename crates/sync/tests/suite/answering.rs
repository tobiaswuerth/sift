use std::error::Error;
use std::io::{PipeReader, PipeWriter, pipe};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_encode::models::ModelAt;
use sift_encode::{
    AgentPlace, AgentSite, Agents, AgentsMade, JOIN_WAIT, ModelTold, ModelUsed, Reached, Starting, Wires, WorkerFault,
};
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::{AnswerWork, CallWork, ModelAnswer, ModelCall};
use sift_proto::lengths::RowLengths;
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelFacts, ModelKind, PictureWindow, VERSION};
use sift_testkit::clock::Still;
use sift_testkit::reader::whole;

pub(crate) const HANG: Duration = Duration::from_secs(8);
const WIDTH: u32 = 3;
const MODEL: u32 = 1;
const CALLS_AHEAD: u32 = 4;
const WRITTEN: &str = "words written by the agent";

pub(crate) struct AgentSide {
    pub(crate) calls: Receiver<ModelCall>,
    said: PipeWriter,
}

impl AgentSide {
    pub(crate) fn answer(&mut self, call: &ModelCall) -> Result<(), Box<dyn Error>> {
        let work = match &call.work {
            CallWork::Encode { rows } => {
                AnswerWork::Vectors { width: WIDTH, values: rows.iter().flat_map(|_| [1.0, 0.0, 0.0]).collect() }
            }
            CallWork::Read { crops } => AnswerWork::Written { texts: crops.iter().map(|_| whole(WRITTEN)).collect() },
            CallWork::Rank { .. } | CallWork::Outline { .. } | CallWork::Describe { .. } => {
                return Err("another kind of work".into());
            }
        };
        Ok(send(&mut self.said, &AgentTold::Answer(ModelAnswer { id: call.head.id, micros: 1, work }))?)
    }

    pub(crate) fn put_off(&mut self, call: &ModelCall) -> Result<(), Box<dyn Error>> {
        let reason = "the model has no room".to_owned();
        Ok(send(&mut self.said, &AgentTold::NotNow { call: call.head.id, reason })?)
    }

    pub(crate) fn fail(&mut self, call: &ModelCall) -> Result<(), Box<dyn Error>> {
        let reason = "the worker ended on it".to_owned();
        Ok(send(&mut self.said, &AgentTold::Failed { call: call.head.id, model: MODEL, reason })?)
    }
}

fn greeting(kind: ModelKind, ahead: u32) -> [AgentTold; 2] {
    let package = ContentHash::of(b"a fictional model");
    let width = if kind == ModelKind::Embedding { WIDTH } else { 0 };
    let facts = ModelFacts {
        package,
        width,
        lengths: RowLengths::every(4096),
        most_rows: 1,
        sizes: vec![1 << 30],
        window: PictureWindow::default(),
        apart: false,
    };
    let joined = AgentTold::Joined { version: VERSION, devices: Vec::new() };
    [joined, AgentTold::Facts { model: MODEL, facts, size: 1 << 30, ahead }]
}

fn heard_by_the_agent(mut heard: PipeReader, calls: &mpsc::Sender<ModelCall>) {
    while let Ok(Some(asked)) = receive::<EngineAsk>(&mut heard) {
        if let EngineAsk::Call(call) = asked {
            drop(calls.send(call));
        }
    }
}

pub(crate) fn agent(kind: ModelKind) -> Result<(AgentSite, AgentSide), Box<dyn Error>> {
    agent_taking(kind, CALLS_AHEAD)
}

pub(crate) fn agent_taking(kind: ModelKind, ahead: u32) -> Result<(AgentSite, AgentSide), Box<dyn Error>> {
    let (heard, to) = pipe()?;
    let (from, mut said) = pipe()?;
    for told in greeting(kind, ahead) {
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

pub(crate) fn model_at(site: AgentSite, kind: ModelKind) -> ModelAt {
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
    let width = if kind == ModelKind::Embedding { WIDTH } else { 0 };
    ModelAt::new(agents, MODEL, ModelTold { package: ContentHash::of(b"a fictional model"), width, longest: 4096 })
}
