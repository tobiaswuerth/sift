use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::page::{DecoderTask, PageEnd};
use sift_core::time::Clock;
use sift_encode::models::{CropKind, LinkedModel, ModelAt, PageWork};
use sift_encode::{
    AgentPlace, AgentSite, Agents, AgentsMade, CallShape, Decoder, JOIN_WAIT, ModelSeam, ModelTold, ModelUsed,
    Outliner, Reached, Starting, Submitted, Wires, WorkerFault,
};
use sift_proto::agent::{AgentSign, AgentTold, HostingStands, HostingTold, MachineState, ModelLoading};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::{AnswerWork, CropAsked, ModelAnswer, ModelCall, OutlinedRegion};
use sift_proto::lengths::RowLengths;
use sift_proto::page::{PIXEL_BYTES, Picture};
use sift_proto::reading::PageText;
use sift_proto::stream::{frame, receive};
use sift_proto::worker::{ModelFacts, ModelKind, PictureWindow, VERSION};
use sift_testkit::clock::Still;

use crate::pipes::{Feed, Mouth};

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;

const LENGTHS: RowLengths = RowLengths::every(16);
pub(crate) const HANG: Duration = Duration::from_secs(8);
pub(crate) const TOKEN: &str = "s3cret";
pub(crate) const ENGINE: &str = "engine.example";
pub(crate) const GONE: &str = "the connection to the agent ended";
pub(crate) const SILENT: &str = "the agent gave no sign for 10 s";
pub(crate) const SILENCE: Duration = Duration::from_secs(10);

type Voice = Arc<Mutex<Option<Sender<Vec<u8>>>>>;

pub(crate) struct AgentEnd {
    heard: Option<Feed>,
    voice: Voice,
    named: Vec<ContentHash>,
    pub(crate) lodged: Mutex<Vec<u32>>,
}

impl AgentEnd {
    pub(crate) fn hear(&mut self) -> Result<Option<EngineAsk>, String> {
        let feed = self.heard.as_mut().ok_or("the agent was deafened")?;
        receive(feed).map_err(|error| error.to_string())
    }

    pub(crate) fn asked(&mut self) -> Result<EngineAsk, String> {
        self.hear()?.ok_or_else(|| "the engine hung up".to_owned())
    }

    pub(crate) fn call(&mut self) -> Result<ModelCall, String> {
        let asked = self.asked()?;
        if let EngineAsk::Call(call) = asked { Ok(call) } else { Err(format!("a call was expected, not {asked:?}")) }
    }

    pub(crate) fn assert_joining(&mut self, uses: &[ModelUsed]) -> Tested {
        let join = EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: ENGINE.to_owned() };
        assert_eq!(self.asked()?, join);
        for (number, used) in (1..).zip(uses) {
            let (package, beside) = (used.package.clone(), used.beside.clone());
            assert_eq!(self.asked()?, EngineAsk::Uses { model: number, package, beside });
        }
        self.named = uses.iter().map(|used| used.package.hash).collect();
        Ok(())
    }

    pub(crate) fn say_bytes(&self, bytes: Vec<u8>) {
        if let Some(sender) = locked(&self.voice).as_ref() {
            drop(sender.send(bytes));
        }
    }

    pub(crate) fn state(&self) -> MachineState {
        let lies = |package: &ContentHash| HostingTold {
            package: *package,
            card: None,
            stands: HostingStands::In,
            size: 1,
            bytes: 1,
            why: String::new(),
        };
        let lodged = locked(&self.lodged).clone();
        let named = (1..).zip(&self.named).filter(|(model, _)| lodged.contains(model));
        MachineState { devices: Vec::new(), hostings: named.map(|(_, package)| lies(package)).collect() }
    }

    pub(crate) fn say(&self, told: &AgentTold) -> Tested {
        if let AgentTold::Facts { model, .. } = told {
            locked(&self.lodged).push(*model);
        }
        let mut bytes = Vec::new();
        frame(&mut bytes, told)?;
        self.say_bytes(bytes);
        Ok(())
    }

    pub(crate) fn answer(&self, id: u64, work: AnswerWork) -> Tested {
        self.say(&AgentTold::Answer(ModelAnswer { id, micros: 1, work }))
    }

    pub(crate) fn cut(&self) {
        locked(&self.voice).take();
    }

    pub(crate) fn deafen(&mut self) {
        self.heard = None;
    }
}

pub(crate) struct Door {
    pub(crate) greeting: Vec<AgentTold>,
    pub(crate) hangs_up: bool,
    pub(crate) unreachable: Option<WorkerFault>,
    pub(crate) takes: Option<usize>,
}

impl Default for Door {
    fn default() -> Self {
        let greeting = vec![AgentTold::Joined { version: VERSION, devices: Vec::new() }];
        Self { greeting, hangs_up: false, unreachable: None, takes: None }
    }
}

pub(crate) struct Host {
    door: Arc<Mutex<Door>>,
    ends: Receiver<AgentEnd>,
    joins: Arc<AtomicUsize>,
}

impl Host {
    pub(crate) fn next(&self) -> Result<AgentEnd, mpsc::RecvTimeoutError> {
        self.ends.recv_timeout(HANG)
    }

    pub(crate) fn joins(&self) -> usize {
        self.joins.load(Ordering::SeqCst)
    }

    pub(crate) fn set(&self, door: Door) {
        *locked(&self.door) = door;
    }
}

fn arrival(door: &Mutex<Door>, ends: &Sender<AgentEnd>) -> Result<Reached, WorkerFault> {
    let door = locked(door);
    if let Some(fault) = &door.unreachable {
        return Err(fault.clone());
    }
    let (to, heard) = mpsc::channel();
    let (said, from) = mpsc::channel();
    for told in &door.greeting {
        let mut bytes = Vec::new();
        frame(&mut bytes, told).map_err(|error| WorkerFault::Ended(error.to_string()))?;
        drop(said.send(bytes));
    }
    let voice: Voice = Arc::new(Mutex::new((!door.hangs_up).then_some(said)));
    let hanging = Arc::clone(&voice);
    drop(ends.send(AgentEnd {
        heard: Some(Feed::new(heard, Some(HANG))),
        voice,
        named: Vec::new(),
        lodged: Mutex::default(),
    }));
    let wires = Wires {
        to: Box::new(Mouth { sender: to, takes: door.takes }),
        from: Box::new(Feed::new(from, None)),
        hang_up: Box::new(move || drop(locked(&hanging).take())),
    };
    Ok(Reached { wires, token: TOKEN.to_owned() })
}

pub(crate) fn host(name: &str) -> (Host, AgentSite) {
    host_at(name, AgentPlace::Here)
}

pub(crate) fn far_host(name: &str) -> (Host, AgentSite) {
    host_at(name, AgentPlace::Elsewhere)
}

fn host_at(name: &str, place: AgentPlace) -> (Host, AgentSite) {
    let door = Arc::new(Mutex::new(Door::default()));
    let joins = Arc::new(AtomicUsize::new(0));
    let (sender, ends) = mpsc::channel();
    let (opened, counted) = (Arc::clone(&door), Arc::clone(&joins));
    let join = move || {
        counted.fetch_add(1, Ordering::SeqCst);
        arrival(&opened, &sender)
    };
    (Host { door, ends, joins }, AgentSite { name: name.to_owned(), place, join: Box::new(join) })
}

const JOINING: &str = "sift-agent-join";

type Started = Arc<Mutex<Vec<JoinHandle<()>>>>;

#[derive(Default)]
struct Threads {
    joins: Started,
    others: Started,
}

fn waited(started: &Started) {
    let threads = std::mem::take(&mut *locked(started));
    for thread in threads {
        drop(thread.join());
    }
}

impl Threads {
    fn starting(&self) -> Starting {
        let (joins, others) = (Arc::clone(&self.joins), Arc::clone(&self.others));
        Arc::new(move |name, task| {
            let started = if name == JOINING { &joins } else { &others };
            let thread = std::thread::Builder::new().name(name).spawn(task)?;
            locked(started).push(thread);
            Ok(())
        })
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        waited(&self.joins);
        waited(&self.others);
    }
}

pub(crate) struct Rig {
    pub(crate) agents: Arc<Agents>,
    pub(crate) clock: Arc<Still>,
    threads: Threads,
}

impl Rig {
    pub(crate) fn settle(&self) {
        waited(&self.threads.joins);
    }

    pub(crate) fn connected(
        &self,
        hosts: &[&Host],
        uses: &[ModelUsed],
    ) -> Result<Vec<AgentEnd>, Box<dyn std::error::Error>> {
        let _standing = decoder(&self.agents, 1).standing();
        self.settle();
        let joined = |host: &&Host| -> Result<AgentEnd, Box<dyn std::error::Error>> {
            let mut agent = host.next()?;
            agent.assert_joining(uses)?;
            Ok(agent)
        };
        hosts.iter().map(joined).collect()
    }

    pub(crate) fn fence(&self, agents: &mut [&mut AgentEnd]) -> Tested {
        let asked = std::thread::scope(|scope| {
            let asking = scope.spawn(|| self.agents.states().len());
            let mut asked = Vec::new();
            for agent in agents.iter_mut() {
                asked.push(agent.asked()?);
                agent.say(&AgentTold::State(agent.state()))?;
            }
            asking.join().map_err(|_broke| "the asker broke")?;
            Ok::<_, Box<dyn std::error::Error>>(asked)
        })?;
        assert_eq!(asked, vec![EngineAsk::Status; agents.len()]);
        Ok(())
    }
}

pub(crate) fn made(
    sites: Vec<AgentSite>,
    uses: Vec<ModelUsed>,
    clock: Arc<dyn Clock>,
    starting: Starting,
) -> Arc<Agents> {
    Agents::new(AgentsMade { sites, uses, engine: ENGINE.to_owned(), clock, starting, join_wait: JOIN_WAIT })
}

pub(crate) fn rig(sites: Vec<AgentSite>, uses: Vec<ModelUsed>) -> Rig {
    joined_within(JOIN_WAIT, sites, uses)
}

pub(crate) fn joined_within(join_wait: Duration, sites: Vec<AgentSite>, uses: Vec<ModelUsed>) -> Rig {
    let (still, threads) = (Arc::new(Still::default()), Threads::default());
    let (engine, clock, starting) = (ENGINE.to_owned(), Arc::<Still>::clone(&still), threads.starting());
    let agents = Agents::new(AgentsMade { sites, uses, engine, clock, starting, join_wait });
    Rig { agents, clock: still, threads }
}

pub(crate) struct Clocked {
    pub(crate) agents: Arc<Agents>,
    _threads: Threads,
}

pub(crate) fn clocked(sites: Vec<AgentSite>, uses: Vec<ModelUsed>, clock: Arc<dyn Clock>) -> Clocked {
    let threads = Threads::default();
    let agents = made(sites, uses, clock, threads.starting());
    Clocked { agents, _threads: threads }
}

pub(crate) fn alone() -> (Host, Rig) {
    let (host, site) = host("desk");
    (host, rig(vec![site], vec![used(1)]))
}

pub(crate) fn used(number: u32) -> ModelUsed {
    let folder = format!("models/model-{number}");
    let package = PackageAt { hash: ContentHash::of(folder.as_bytes()), kind: ModelKind::Embedding, folder };
    ModelUsed { package, beside: None }
}

pub(crate) fn told() -> ModelTold {
    ModelTold { package: ContentHash::of(b"a fictional model"), width: 3, longest: 16 }
}

pub(crate) const fn shaped(size: u64, rows: u32) -> CallShape {
    CallShape { lengths: LENGTHS, ..CallShape::of(size, rows) }
}

pub(crate) fn facts(model: u32, size: u64, most_rows: u32, ahead: u32) -> AgentTold {
    let package = ContentHash::of(b"a fictional model");
    let facts = ModelFacts {
        package,
        width: 3,
        lengths: LENGTHS,
        most_rows,
        sizes: vec![size],
        window: PictureWindow::default(),
        apart: false,
    };
    AgentTold::Facts { model, facts, size, ahead }
}

pub(crate) fn loading_sign(model: u32) -> AgentTold {
    loading_for(model, 2_000)
}

pub(crate) fn loading_for(model: u32, spent_ms: u64) -> AgentTold {
    let loading = ModelLoading { model, step: 1, steps: 4, spent_ms, usual_ms: 4_000 };
    AgentTold::Sign(AgentSign { calls: Vec::new(), loading: vec![loading] })
}

pub(crate) fn outliner(rig: &Arc<Agents>, model: u32) -> LinkedModel<PageWork> {
    ModelAt::new(Arc::clone(rig), model, told()).doing(PageWork)
}

pub(crate) fn decoder(rig: &Arc<Agents>, model: u32) -> LinkedModel<CropKind> {
    ModelAt::new(Arc::clone(rig), model, told()).doing(CropKind { describes: false })
}

pub(crate) fn describer(rig: &Arc<Agents>, model: u32) -> LinkedModel<CropKind> {
    ModelAt::new(Arc::clone(rig), model, told()).doing(CropKind { describes: true })
}

pub(crate) fn picture(width: u32, height: u32, shade: u8) -> Result<Picture, sift_core::wire::Damaged> {
    let length = width.saturating_mul(height).saturating_mul(PIXEL_BYTES);
    Picture::new(width, height, vec![shade; usize::try_from(length).unwrap_or(0)])
}

pub(crate) fn asked_crop(shade: u8) -> Result<CropAsked, sift_core::wire::Damaged> {
    Ok(CropAsked { task: DecoderTask::Text, picture: picture(8, 8, shade)? })
}

pub(crate) fn write(model: &dyn Decoder, shade: u8) -> Result<Submitted<PageText>, Box<dyn std::error::Error>> {
    Ok(model.write(asked_crop(shade)?)?)
}

pub(crate) fn outline(model: &dyn Outliner) -> Result<Submitted<Vec<Vec<OutlinedRegion>>>, Box<dyn std::error::Error>> {
    Ok(model.outline(vec![picture(8, 8, 1)?])?)
}

pub(crate) fn text(said: &str) -> PageText {
    PageText { text: said.to_owned(), end: PageEnd::Whole }
}

pub(crate) fn written(said: &str) -> AnswerWork {
    AnswerWork::Written { texts: vec![text(said)] }
}

pub(crate) fn pages() -> AnswerWork {
    AnswerWork::Outlined { pages: vec![Vec::new()] }
}
