use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use sift_agent::grouping::group_of;
use sift_agent::known::WorkerKey;
use sift_agent::workers::WorkerStarter;
use sift_core::hash::ContentHash;
use sift_core::page::DecoderTask;
use sift_encode::{Encoder, Urgency, Wires};
use sift_plan::hosting::{DeviceId, DevicePlace};
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::{AnswerWork, CallHead, CallWork, CropAsked, ModelCall};
use sift_proto::page::Picture;
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelForm, ModelKind, VERSION, WorkerNews, WorkerOrder};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::programs::WorkerTalk;
use sift_testkit::ranker::FakeRanker;
use sift_testkit::reader::{PageLot, ReaderFake, page_region, pictured, whole};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::vouched::hang_up_on;
use sift_testkit::worker::{FakeWorkers, Serving};

type Tested = Result<(), Box<dyn std::error::Error>>;

const TOKEN: &str = "right";

struct Joined {
    wires: Wires,
    calls: u64,
}

impl Joined {
    fn to(serving: &Serving, token: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let reached = (serving.site("fake").join)()?;
        let mut wires = reached.wires;
        let join = EngineAsk::Join { version: VERSION, token: token.to_owned(), engine: "tested".to_owned() };
        send(&mut wires.to, &join)?;
        Ok(Self { wires, calls: 0 })
    }

    fn told(&mut self) -> Result<Option<AgentTold>, std::io::Error> {
        receive(&mut self.wires.from)
    }

    fn uses(&mut self, model: u32, kind: ModelKind) -> Result<(), std::io::Error> {
        let name = format!("fictional/model-{model}");
        let package = PackageAt { hash: ContentHash::of(name.as_bytes()), kind, folder: name };
        send(&mut self.wires.to, &EngineAsk::Uses { model, package, beside: None })
    }

    fn call(&mut self, model: u32, work: CallWork) -> Result<(), std::io::Error> {
        self.calls = self.calls.saturating_add(1);
        let head = CallHead { id: self.calls, model, search: false };
        send(&mut self.wires.to, &EngineAsk::Call(ModelCall { head, work }))
    }

    fn settled(&mut self) -> Result<AgentTold, Box<dyn std::error::Error>> {
        loop {
            let told = self.told()?.ok_or("the agent hung up")?;
            if matches!(told, AgentTold::Answer(_) | AgentTold::Refused { .. } | AgentTold::Failed { .. }) {
                return Ok(told);
            }
        }
    }

    fn answered(&mut self) -> Result<AnswerWork, Box<dyn std::error::Error>> {
        let told = self.settled()?;
        let AgentTold::Answer(answer) = told else { return Err(format!("{told:?}").into()) };
        Ok(answer.work)
    }
}

fn expected_vectors(rows: Vec<Vec<u32>>) -> Result<AnswerWork, Box<dyn std::error::Error>> {
    let values = Fake::new("m").submit(rows, Urgency::Bulk)?.finish()?.concat();
    Ok(AnswerWork::Vectors { width: 128, values })
}

fn assert_answered(kind: ModelKind, work: CallWork, expected: &AnswerWork) -> Tested {
    let reader = Arc::new(ReaderFake::with(1));
    reader.page("quay.pdf", 1, PageLot::Read(whole("marl")))?;
    let script = WorkerScript { reader: Some(reader), ..WorkerScript::new(Fake::new("m")) };
    let serving = Serving::with(TOKEN, script)?;
    let mut engine = Joined::to(&serving, TOKEN)?;
    engine.uses(1, kind)?;
    engine.call(1, work)?;
    assert_eq!(&engine.answered()?, expected);
    let asked: Vec<u32> = serving.asked().iter().map(|head| head.model).collect();
    assert_eq!(asked, [1]);
    Ok(())
}

#[test]
fn a_fake_agent_answers_rows_over_its_trusted_door() -> Tested {
    let rows = vec![vec![1, 2]];
    assert_answered(ModelKind::Embedding, CallWork::Encode { rows: rows.clone() }, &expected_vectors(rows)?)
}

#[test]
fn a_fake_agent_outlines_a_page_and_reads_a_crop_as_its_reader_says() -> Tested {
    let page = pictured("quay.pdf", 1)?;
    let outlined = AnswerWork::Outlined { pages: vec![vec![page_region(&page, "marl".to_owned())]] };
    assert_answered(ModelKind::Layout, CallWork::Outline { pages: vec![page.clone()], lines: None }, &outlined)?;
    let crops = vec![CropAsked { task: DecoderTask::Text, picture: page }];
    let written = AnswerWork::Written { texts: vec![whole("marl")] };
    assert_answered(ModelKind::Reading, CallWork::Read { crops }, &written)
}

#[test]
fn a_fake_agent_scores_a_pair_by_its_length_unless_it_is_given_a_ranker() -> Tested {
    let lengths = Serving::local(TOKEN, WorkerScript::new(Fake::new("m")))?;
    let ranker = Arc::new(FakeRanker::new("rank"));
    let script = WorkerScript { ranker: Some(Arc::clone(&ranker)), ..WorkerScript::new(Fake::new("m")) };
    let ranking = Serving::local(TOKEN, script)?;
    for (serving, expected) in [(&lengths, vec![3.0, 1.0]), (&ranking, vec![0.0, 0.0])] {
        let mut engine = Joined::to(serving, TOKEN)?;
        engine.uses(1, ModelKind::Ranking)?;
        engine.call(1, CallWork::Rank { pairs: vec![vec![1, 2, 3], vec![4]] })?;
        assert_eq!(engine.answered()?, AnswerWork::Scores { values: expected });
    }
    assert_eq!(ranker.ranked(), 2);
    Ok(())
}

#[test]
fn a_local_fake_agent_passes_on_a_refusal_and_refuses_a_wrong_token() -> Tested {
    let failing = Fake::with("m", Manner { failing_from: Some(0), ..Manner::default() });
    let serving = Serving::local(TOKEN, WorkerScript::new(failing))?;
    let mut stranger = Joined::to(&serving, "wrong")?;
    assert!(matches!(stranger.told()?, Some(AgentTold::Refused { call: 0, ref reason }) if reason.contains("token")));
    let mut engine = Joined::to(&serving, TOKEN)?;
    engine.uses(1, ModelKind::Embedding)?;
    engine.call(1, CallWork::Encode { rows: vec![vec![1]] })?;
    let refused = AgentTold::Refused { call: 1, reason: "the fake encoder was told to fail, at call 0".to_owned() };
    assert_eq!(engine.settled()?, refused);
    Ok(())
}

#[test]
fn a_fake_agent_on_a_bound_listener_answers_at_its_address_and_a_resumed_call_arrives() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let pausing = Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() });
    let serving = Serving::on(listener, TOKEN, WorkerScript::new(pausing))?;
    assert_eq!(serving.address, address);
    let mut engine = Joined::to(&serving, TOKEN)?;
    engine.uses(1, ModelKind::Embedding)?;
    engine.call(1, CallWork::Encode { rows: vec![vec![5]] })?;
    serving.resume();
    assert_eq!(engine.answered()?, expected_vectors(vec![vec![5]])?);
    Ok(())
}

#[test]
fn a_cutting_agent_ends_its_first_engine_at_the_answer_past_its_count_and_serves_later_ones() -> Tested {
    let serving = Serving::cutting(TOKEN, WorkerScript::new(Fake::new("m")), 0)?;
    let mut first = Joined::to(&serving, TOKEN)?;
    first.uses(1, ModelKind::Embedding)?;
    first.call(1, CallWork::Encode { rows: vec![vec![1]] })?;
    assert_eq!(first.settled().ok(), None);
    let mut later = Joined::to(&serving, TOKEN)?;
    send(&mut later.wires.to, &EngineAsk::Status)?;
    let joined = later.told()?;
    assert!(matches!(joined, Some(AgentTold::Joined { version: VERSION, .. })), "{joined:?}");
    loop {
        if matches!(later.told()?.ok_or("the agent hung up")?, AgentTold::State(_)) {
            return Ok(());
        }
    }
}

#[test]
fn a_scripted_worker_speaks_the_workers_conversation() -> Tested {
    let workers = FakeWorkers::new(Arc::new(WorkerScript::new(Fake::new("m"))));
    let device = DeviceId { machine: 0, place: DevicePlace::Processor };
    let key = WorkerKey { group: group_of(ModelKind::Reading, &ModelForm::Graph { threads: 1 }), device };
    let mut talk = WorkerTalk::over(workers.start(key)?);
    talk.tell(&WorkerOrder::Hello { version: VERSION })?;
    assert_eq!(talk.hear()?, Some(WorkerNews::Greeted { version: VERSION }));
    let picture = Picture::new(1, 1, vec![0; 3])?;
    let head = CallHead { id: 9, model: 2, search: false };
    let describe = WorkerOrder::Call(ModelCall { head, work: CallWork::Describe { crops: vec![picture] } });
    talk.tell(&describe)?;
    let refused = WorkerNews::Refused { call: 9, reason: "no such model is loaded".to_owned() };
    assert_eq!(talk.hear()?, Some(refused));
    talk.tell(&WorkerOrder::Unload { model: 2 })?;
    assert_eq!(talk.hear()?, Some(WorkerNews::Unloaded { model: 2 }));
    talk.tell(&WorkerOrder::Bye)?;
    assert_eq!(talk.hear()?, None);
    assert_eq!(workers.orders().len(), 4);
    drop(talk);
    workers.join();
    Ok(())
}

#[test]
fn a_listener_told_to_hang_up_takes_each_caller_and_lets_it_go() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    hang_up_on(listener, 2);
    for _ in 0..2 {
        assert_eq!(TcpStream::connect(address)?.read(&mut [0; 1])?, 0);
    }
    Ok(())
}
