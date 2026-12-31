use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::wire::Damaged;
use sift_encode::models::{LinkedModel, ModelAt};
use sift_encode::paging::PageModels;
use sift_encode::words::RowWords;
use sift_encode::{AgentSite, Encoder, ModelUsed, Reached, Urgency, WorkerFault};
use sift_proto::asks::PackageAt;
use sift_proto::calls::{CallWork, ModelCall};
use sift_proto::page::{MOST_PIXELS, Picture};
use sift_proto::worker::{ModelKind, WorkerOrder};
use sift_testkit::encoder::{FAKE_WIDTH, Fake};
use sift_testkit::looking::read_through;
use sift_testkit::reader::{PageLot, ReaderFake, whole};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{GONE, Rig, TOKEN, Tested, decoder, outliner, picture, rig, told, used};
use crate::words::row_words;

fn worded(rig: &Rig) -> Result<(tempfile::TempDir, LinkedModel<RowWords>), Box<dyn std::error::Error>> {
    let (folder, words) = row_words("", "")?;
    Ok((folder, ModelAt::new(Arc::clone(&rig.agents), 1, told()).doing(words)))
}

#[test]
fn a_search_is_encoded_by_an_agent_that_has_the_token() -> Tested {
    let serving = Serving::start(TOKEN, Fake::new("a fictional key"))?;
    let rig = rig(vec![serving.site("desk")], vec![used(1)]);
    let (_folder, model) = worded(&rig)?;
    let vectors = model.submit(vec![vec![1, 2], vec![3]], Urgency::Search)?.finish()?;
    let width = usize::try_from(FAKE_WIDTH)?;
    assert_eq!(vectors.iter().map(Vec::len).collect::<Vec<_>>(), [width, width]);
    let asked: Vec<_> = serving.asked().into_iter().map(|head| head.search).collect();
    assert_eq!(asked, [true]);
    Ok(())
}

#[test]
fn an_agent_refuses_an_engine_with_a_wrong_token() -> Tested {
    let serving = Serving::start(TOKEN, Fake::new("a fictional key"))?;
    let AgentSite { name, place, join } = serving.site("desk");
    let wrong = move || join().map(|Reached { wires, .. }| Reached { wires, token: "another".to_owned() });
    let rig = rig(vec![AgentSite { name, place, join: Box::new(wrong) }], vec![used(1)]);
    let state = rig.agents.states().into_iter().next().ok_or("a state")?.state.map_err(|away| away.fault);
    let said = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";
    assert_eq!(state, Err(WorkerFault::Refused(said.to_owned())));
    Ok(())
}

#[test]
fn a_call_after_the_agent_cut_the_connection_reaches_it_anew() -> Tested {
    let serving = Serving::cutting(TOKEN, WorkerScript::new(Fake::new("a fictional key")), 0)?;
    let rig = rig(vec![serving.site("desk")], vec![used(1)]);
    let (_folder, model) = worded(&rig)?;
    let lost = model.submit(vec![vec![1]], Urgency::Search)?.finish();
    assert_eq!(lost, Err(WorkerFault::Ended(GONE.to_owned())));
    let answered = model.submit(vec![vec![1]], Urgency::Search)?.finish()?;
    assert_eq!(answered.len(), 1);
    Ok(())
}

fn using(number: u32, kind: ModelKind) -> ModelUsed {
    let ModelUsed { package, beside } = used(number);
    ModelUsed { package: PackageAt { kind, ..package }, beside }
}

fn seen(page: &Picture) -> ContentHash {
    ContentHash::of(page.pixels())
}

fn sent(order: WorkerOrder) -> Vec<Picture> {
    let WorkerOrder::Call(ModelCall { work, .. }) = order else { return Vec::new() };
    match work {
        CallWork::Outline { pages, .. } => pages,
        CallWork::Read { crops } => crops.into_iter().map(|crop| crop.picture).collect(),
        CallWork::Describe { crops } => crops,
        CallWork::Encode { .. } | CallWork::Rank { .. } => Vec::new(),
    }
}

#[test]
fn a_page_of_the_most_pixels_goes_to_an_agent_over_tls_and_its_text_comes_back() -> Tested {
    const LARGEST_SIDE: u32 = 2048;
    let page = picture(LARGEST_SIDE, LARGEST_SIDE, 7)?;
    assert_eq!(page.width() * page.height(), MOST_PIXELS);
    assert_eq!(picture(LARGEST_SIDE + 1, LARGEST_SIDE, 7), Err(Damaged));
    let fake = Arc::new(ReaderFake::with(1));
    fake.stranger(PageLot::Read(whole("the lighthouse at dusk")));
    let script = WorkerScript { reader: Some(fake), ..WorkerScript::new(Fake::new("a fictional key")) };
    let serving = Serving::with(TOKEN, script)?;
    let rig = rig(vec![serving.site("desk")], vec![using(1, ModelKind::Layout), using(2, ModelKind::Reading)]);
    let (layout, reader) = (Arc::new(outliner(&rig.agents, 1)), Arc::new(decoder(&rig.agents, 2)));
    let models = PageModels { outliner: layout, reader, describer: None, lined: false };
    assert_eq!(read_through(&models, &page)?.text.trim(), "the lighthouse at dusk");
    let arrived: Vec<Picture> = serving.orders().into_iter().flat_map(sent).collect();
    assert_eq!(arrived.iter().map(seen).collect::<Vec<_>>(), [seen(&page); 2]);
    Ok(())
}
