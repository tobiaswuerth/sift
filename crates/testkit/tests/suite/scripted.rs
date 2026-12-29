use std::io;
use std::sync::Arc;

use sift_core::page::DecoderTask;
use sift_encode::{CROWDED, WorkerFault};
use sift_proto::calls::{AnswerWork, CallHead, CallWork, CropAsked, ModelAnswer, ModelCall};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelForm, ModelKind, ModelLoad, VERSION, WorkerNews, WorkerOrder};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::ranker::FakeRanker;
use sift_testkit::reader::{PageLot, ReaderFake, derived_text, page_region, pictured, whole};
use sift_testkit::scripted::{OrdersHeard, WorkerScript, converse};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MODEL: u32 = 1;
const CALL: u64 = 5;

fn conversed(script: &WorkerScript, orders: &[WorkerOrder]) -> io::Result<Vec<WorkerNews>> {
    let (mut asked, mut said) = (Vec::new(), Vec::new());
    for order in orders {
        send(&mut asked, order)?;
    }
    converse(script, &OrdersHeard::default(), &mut asked.as_slice(), &mut said)?;
    let mut from = said.as_slice();
    std::iter::from_fn(|| receive(&mut from).transpose()).collect()
}

fn worked(script: &WorkerScript, kind: ModelKind, work: CallWork) -> io::Result<Vec<WorkerNews>> {
    let form = ModelForm::Graph { threads: 1 };
    let load = ModelLoad { model: MODEL, kind, package: "fictional/model".to_owned(), form, size: 1 };
    let call = ModelCall { head: CallHead { id: CALL, model: MODEL, search: false }, work };
    let orders = [WorkerOrder::Load(load), WorkerOrder::Call(call), WorkerOrder::Turn { model: MODEL }];
    let news = conversed(script, &orders)?;
    Ok(news.into_iter().filter(|told| !matches!(told, WorkerNews::Loaded { .. })).collect())
}

const fn answered(work: AnswerWork) -> WorkerNews {
    WorkerNews::Answer(ModelAnswer { id: CALL, micros: 1, work })
}

const TURNED: WorkerNews = WorkerNews::Turned { model: MODEL, micros: 1, waits: false };

#[test]
fn a_crowded_encoder_and_a_ranker_without_an_agent_refuse_the_call_with_their_words() -> Tested {
    let crowded = WorkerScript::new(Fake::with("m", Manner { crowded: 0..1, ..Manner::default() }));
    let refused = |reason: &str| [WorkerNews::Refused { call: CALL, reason: reason.to_owned() }, TURNED];
    assert_eq!(worked(&crowded, ModelKind::Embedding, CallWork::Encode { rows: vec![vec![1]] })?, refused(CROWDED));
    let gone = FakeRanker::new("rank").faulty(WorkerFault::Unreachable("no agent".to_owned()));
    let failing = WorkerScript { ranker: Some(Arc::new(gone)), ..WorkerScript::new(Fake::new("m")) };
    assert_eq!(worked(&failing, ModelKind::Ranking, CallWork::Rank { pairs: vec![vec![1]] })?, refused("no agent"));
    Ok(())
}

#[test]
fn a_script_without_a_reader_outlines_reads_and_describes_a_picture_by_its_pixels() -> Tested {
    let script = WorkerScript::new(Fake::new("m"));
    let page = pictured("quay.pdf", 1)?;
    let derived = derived_text(&page);
    let outlined = AnswerWork::Outlined { pages: vec![vec![page_region(&page, derived.clone())]] };
    let outline = CallWork::Outline { pages: vec![page.clone()], lines: None };
    assert_eq!(worked(&script, ModelKind::Layout, outline)?, [answered(outlined), TURNED]);
    let read = CallWork::Read { crops: vec![CropAsked { task: DecoderTask::Text, picture: page.clone() }] };
    let describe = CallWork::Describe { crops: vec![page] };
    for (kind, work) in [(ModelKind::Reading, read), (ModelKind::Describing, describe)] {
        let written = AnswerWork::Written { texts: vec![whole(&derived)] };
        assert_eq!(worked(&script, kind, work)?, [WorkerNews::Waits { model: MODEL }, answered(written), TURNED]);
    }
    Ok(())
}

#[test]
fn a_grant_is_taken_without_a_word() -> Tested {
    let orders = [WorkerOrder::Grant { model: MODEL, bytes: 1 << 20 }, WorkerOrder::Hello { version: VERSION }];
    let news = conversed(&WorkerScript::new(Fake::new("m")), &orders)?;
    assert_eq!(news, [WorkerNews::Greeted { version: VERSION }]);
    Ok(())
}

#[test]
fn a_reader_that_ends_while_it_writes_ends_the_worker_without_an_answer() -> Tested {
    let reader = ReaderFake::with(1);
    let page = reader.page("quay.pdf", 1, PageLot::Ends)?;
    let script = WorkerScript { reader: Some(Arc::new(reader)), ..WorkerScript::new(Fake::new("m")) };
    let read = CallWork::Read { crops: vec![CropAsked { task: DecoderTask::Text, picture: page }] };
    assert_eq!(worked(&script, ModelKind::Reading, read)?, [WorkerNews::Waits { model: MODEL }]);
    Ok(())
}
