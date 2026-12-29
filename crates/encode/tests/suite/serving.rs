use std::sync::Arc;

use sift_encode::models::{LinkedModel, ModelAt};
use sift_encode::words::RowWords;
use sift_encode::{AgentSite, Encoder, Reached, Urgency, WorkerFault};
use sift_testkit::encoder::{FAKE_WIDTH, Fake};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{GONE, Rig, TOKEN, Tested, rig, told, used};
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
