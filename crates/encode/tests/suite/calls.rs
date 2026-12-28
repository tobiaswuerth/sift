use sift_core::page::DecoderTask;
use sift_encode::models::{LinkedModel, ModelAt};
use sift_encode::words::RowWords;
use sift_encode::{Decoder, Encoder, Outliner, Ranker, Urgency, WorkerFault};
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::calls::{AnswerWork, CallHead, CallWork, CropAsked, ModelCall};

use crate::rig::{
    GONE, Tested, alone, decoder, describer, facts, outline, outliner, pages, picture, text, told, used, write, written,
};
use crate::words::row_words;

const UNVECTORED: &str =
    "the model answered something else than one vector for each row: use the same sift on both ends";
const UNSCORED: &str = "the model answered something else than one score for each pair: use the same sift on both ends";
const UNOUTLINED: &str =
    "the model answered something else than the regions of each page: use the same sift on both ends";
const UNWRITTEN: &str = "the model answered something else than the text of one crop: use the same sift on both ends";

pub(crate) fn worded(
    rig: &crate::rig::Rig,
) -> Result<(tempfile::TempDir, LinkedModel<RowWords>), Box<dyn std::error::Error>> {
    let (folder, words) = row_words("", "")?;
    let at = ModelAt::new(std::sync::Arc::clone(&rig.agents), 1, told());
    Ok((folder, at.doing(words)))
}

fn refused(reason: &str) -> WorkerFault {
    WorkerFault::Refused(reason.to_owned())
}

#[test]
fn a_call_carries_its_number_model_urgency_and_rows() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let bulk = model.submit(vec![vec![1, 2]], Urgency::Bulk)?;
    let search = model.rank(vec![vec![4], vec![5, 6]], Urgency::Search)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let encode = CallWork::Encode { rows: vec![vec![1, 2]] };
    assert_eq!(agent.call()?, ModelCall { head: CallHead { id: 1, model: 1, search: false }, work: encode });
    let rank = CallWork::Rank { pairs: vec![vec![4], vec![5, 6]] };
    assert_eq!(agent.call()?, ModelCall { head: CallHead { id: 2, model: 1, search: true }, work: rank });
    drop((bulk, search));
    Ok(())
}

#[test]
fn answers_out_of_order_reach_the_callers_that_asked() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let first = model.submit(vec![vec![1]], Urgency::Search)?;
    let second = model.submit(vec![vec![2], vec![3]], Urgency::Search)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let (one, two) = (agent.call()?.head.id, agent.call()?.head.id);
    agent.answer(two, AnswerWork::Vectors { width: 2, values: vec![3.0, 4.0, 5.0, 6.0] })?;
    agent.answer(one, AnswerWork::Vectors { width: 2, values: vec![1.0, 2.0] })?;
    assert_eq!(second.finish()?, [vec![3.0, 4.0], vec![5.0, 6.0]]);
    assert_eq!(first.finish()?, [vec![1.0, 2.0]]);
    Ok(())
}

#[test]
fn an_empty_call_is_answered_with_no_vectors_and_no_scores() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let vectors = model.submit(Vec::new(), Urgency::Search)?;
    let scores = model.rank(Vec::new(), Urgency::Search)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let (one, two) = (agent.call()?.head.id, agent.call()?.head.id);
    agent.answer(one, AnswerWork::Vectors { width: 3, values: Vec::new() })?;
    agent.answer(two, AnswerWork::Scores { values: Vec::new() })?;
    assert_eq!(vectors.finish()?, Vec::<Vec<f32>>::new());
    assert_eq!(scores.finish()?, Vec::<f32>::new());
    Ok(())
}

#[test]
fn an_answer_of_another_kind_or_count_is_refused() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let wrong = [
        AnswerWork::Scores { values: vec![1.0, 2.0] },
        AnswerWork::Vectors { width: 3, values: vec![1.0; 5] },
        AnswerWork::Vectors { width: 0, values: Vec::new() },
        AnswerWork::Vectors { width: 3, values: vec![1.0; 3] },
    ];
    let mut pending = Vec::new();
    for _ in &wrong {
        pending.push(model.submit(vec![vec![1], vec![2]], Urgency::Search)?);
    }
    let scored = model.rank(vec![vec![1]], Urgency::Search)?;
    let miscounted = model.rank(vec![vec![1]], Urgency::Search)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let kinds = [AnswerWork::Vectors { width: 1, values: vec![1.0] }, AnswerWork::Scores { values: vec![1.0, 2.0] }];
    for work in wrong.into_iter().chain(kinds) {
        let id = agent.call()?.head.id;
        agent.answer(id, work)?;
    }
    for one in pending {
        assert_eq!(one.finish(), Err(refused(UNVECTORED)));
    }
    assert_eq!(scored.finish(), Err(refused(UNSCORED)));
    assert_eq!(miscounted.finish(), Err(refused(UNSCORED)));
    Ok(())
}

#[test]
fn pages_and_crops_answered_wrongly_are_refused_and_the_call_that_follows_is_answered() -> Tested {
    let (desk, rig) = alone();
    let outlining = outliner(&rig.agents, 1);
    let writing = decoder(&rig.agents, 1);
    let mut agent_end = None;
    let wrong_pages = [written("amber"), AnswerWork::Outlined { pages: Vec::new() }];
    for work in wrong_pages {
        let pending = outline(&outlining)?;
        if agent_end.is_none() {
            agent_end.insert(desk.next()?).assert_joining(&[used(1)])?;
        }
        let agent = agent_end.as_mut().ok_or("an agent")?;
        let id = agent.call()?.head.id;
        agent.answer(id, work)?;
        assert_eq!(pending.finish(), Err(refused(UNOUTLINED)));
    }
    let agent = agent_end.as_mut().ok_or("an agent")?;
    let two = AnswerWork::Written { texts: vec![text("one"), text("two")] };
    for work in [AnswerWork::Written { texts: Vec::new() }, two, pages()] {
        let pending = write(&writing, 1)?;
        let id = agent.call()?.head.id;
        agent.answer(id, work)?;
        assert_eq!(pending.finish(), Err(refused(UNWRITTEN)));
    }
    let pending = outline(&outlining)?;
    let id = agent.call()?.head.id;
    agent.answer(id, pages())?;
    assert_eq!(pending.finish()?, vec![Vec::new()]);
    Ok(())
}

#[test]
fn a_page_call_and_a_crop_call_say_what_they_ask() -> Tested {
    let (desk, rig) = alone();
    let outlining = outliner(&rig.agents, 1);
    let page = picture(8, 8, 9)?;
    let outlined = outlining.outline(vec![page.clone()])?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    assert_eq!(agent.call()?.work, CallWork::Outline { pages: vec![page.clone()], lines: None });
    drop(outlined);
    assert_eq!(agent.asked()?, EngineAsk::Withdraw { id: 1 });
    let crop = CropAsked { task: DecoderTask::Table, picture: page.clone() };
    let read = decoder(&rig.agents, 1).write(crop.clone())?;
    assert_eq!(agent.call()?.work, CallWork::Read { crops: vec![crop.clone()] });
    drop(read);
    assert_eq!(agent.asked()?, EngineAsk::Withdraw { id: 2 });
    let described = describer(&rig.agents, 1).write(crop)?;
    assert_eq!(agent.call()?.work, CallWork::Describe { crops: vec![page] });
    drop(described);
    Ok(())
}

#[test]
fn what_the_agent_refuses_or_fails_reaches_the_caller_and_later_calls_go_on() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.say(&AgentTold::Refused { call: id, reason: "the crop is too large".to_owned() })?;
    assert_eq!(first.finish(), Err(refused("the crop is too large")));
    let second = write(&model, 2)?;
    let ended = agent.call()?.head.id;
    agent.say(&AgentTold::Failed { call: ended, model: 1, reason: "the worker ended".to_owned() })?;
    assert_eq!(second.finish(), Err(WorkerFault::Ended("the worker ended".to_owned())));
    let third = write(&model, 3)?;
    let kept = agent.call()?.head.id;
    agent.answer(kept, written("delta"))?;
    assert_eq!(third.finish()?, text("delta"));
    assert_eq!(desk.joins(), 1);
    Ok(())
}

#[test]
fn a_failed_model_fails_its_waiting_calls_and_leaves_those_of_another() -> Tested {
    let (desk, site) = crate::rig::host("desk");
    let rig = crate::rig::rig(vec![site], vec![used(1), used(2)]);
    let (one, two) = (decoder(&rig.agents, 1), decoder(&rig.agents, 2));
    let failing = write(&one, 1)?;
    let kept = write(&two, 2)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1), used(2)])?;
    let (_, other) = (agent.call()?.head.id, agent.call()?.head.id);
    agent.say(&AgentTold::Failed { call: 0, model: 1, reason: "the model would not load".to_owned() })?;
    assert_eq!(failing.finish(), Err(WorkerFault::Ended("the model would not load".to_owned())));
    agent.answer(other, written("ember"))?;
    assert_eq!(kept.finish()?, text("ember"));
    Ok(())
}

#[test]
fn a_refusal_or_failure_of_no_call_breaks_the_link_with_its_reason() -> Tested {
    let breaks = [
        AgentTold::Refused { call: 0, reason: "too many models".to_owned() },
        AgentTold::Failed { call: 0, model: 0, reason: "the agent is leaving".to_owned() },
    ];
    let unreachable = WorkerFault::Unreachable("too many models".to_owned());
    let faults = [unreachable, WorkerFault::Ended("the agent is leaving".to_owned())];
    for (told, fault) in breaks.iter().zip(faults) {
        let (desk, rig) = alone();
        let model = decoder(&rig.agents, 1);
        let pending = write(&model, 1)?;
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        agent.call()?;
        agent.say(told)?;
        assert_eq!(pending.finish(), Err(fault));
        let later = write(&model, 2)?;
        desk.next()?.assert_joining(&[used(1)])?;
        drop(later);
    }
    Ok(())
}

#[test]
fn an_answer_to_a_call_that_was_not_asked_is_dropped() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.answer(99, written("fir"))?;
    agent.answer(id, written("gum"))?;
    agent.answer(id, written("holm"))?;
    assert_eq!(pending.finish()?, text("gum"));
    assert_eq!(desk.joins(), 1);
    Ok(())
}

#[test]
fn a_damaged_or_overlong_frame_breaks_the_link_and_says_what_was_wrong() -> Tested {
    let mut damaged = 1_u64.to_le_bytes().to_vec();
    damaged.extend(0_u64.to_le_bytes());
    damaged.push(7);
    let cases =
        [(damaged, "a message arrived damaged"), (vec![0xff; 16], "a message larger than 256 MiB was announced")];
    for (bytes, cause) in cases {
        let (desk, rig) = alone();
        let model = decoder(&rig.agents, 1);
        let pending = write(&model, 1)?;
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        agent.call()?;
        agent.say_bytes(bytes);
        assert_eq!(pending.finish(), Err(WorkerFault::Ended(format!("{GONE} ({cause})"))));
    }
    Ok(())
}

#[test]
fn a_call_that_cannot_be_sent_fails_with_its_cause() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.say(&facts(1, 8, 8, 2))?;
    agent.answer(id, written("hazel"))?;
    first.finish()?;
    agent.deafen();
    let fault = model.write(crate::rig::asked_crop(2)?).err().ok_or("a fault")?;
    assert_eq!(fault, WorkerFault::Ended(format!("{GONE} (the agent no longer listens)")));
    Ok(())
}

#[test]
fn a_dropped_call_is_withdrawn_only_while_it_is_unanswered() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let dropped = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    drop(dropped);
    assert_eq!(agent.asked()?, EngineAsk::Withdraw { id: 1 });
    let answered = write(&model, 2)?;
    let id = agent.call()?.head.id;
    agent.answer(1, written("iris"))?;
    agent.answer(id, written("juniper"))?;
    assert!(answered.arrived(crate::rig::HANG));
    drop(answered);
    let next = write(&model, 3)?;
    assert_eq!(agent.call()?.head.id, 3);
    drop(next);
    Ok(())
}
