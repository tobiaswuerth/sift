use std::time::Duration;

use sift_encode::{CROWDED, CallShape, Decoder, Encoder, MOST_PENDING, ModelSeam, Urgency, WorkOwed, WorkerFault};
use sift_proto::asks::{EngineAsk, WorkWaits};

use crate::calls::worded;
use crate::rig::{Tested, alone, decoder, facts, host, outliner, rig, told, used, write, written};

#[test]
fn a_model_that_is_not_yet_told_takes_one_call_and_a_told_one_as_many_as_it_is_told() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    assert!(model.standing().roomy);
    let first = write(&model, 1)?;
    assert!(!model.standing().roomy);
    assert_eq!(model.write(crate::rig::asked_crop(2)?).err(), Some(WorkerFault::Crowded));
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.say(&facts(1, 64, 4, 2))?;
    agent.answer(id, written("kelp"))?;
    first.finish()?;
    assert_eq!(model.standing().shape, CallShape { size: 64, rows: 4 });
    let second = write(&model, 2)?;
    let third = write(&model, 3)?;
    assert_eq!(model.write(crate::rig::asked_crop(4)?).err(), Some(WorkerFault::Crowded));
    drop(second);
    assert!(model.standing().roomy);
    let fourth = write(&model, 4)?;
    drop((third, fourth));
    Ok(())
}

#[test]
fn facts_of_nothing_still_leave_a_call_of_one_row() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.say(&facts(1, 0, 0, 0))?;
    agent.answer(id, written("larch"))?;
    pending.finish()?;
    assert_eq!(model.standing().shape, CallShape { size: 1, rows: 1 });
    assert!(model.standing().roomy);
    Ok(())
}

#[test]
fn a_search_call_goes_though_the_model_takes_no_more_batches() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let batch = model.submit(vec![vec![1]], Urgency::Bulk)?;
    let search = model.submit(vec![vec![2]], Urgency::Search)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    assert_eq!((agent.call()?.head.search, agent.call()?.head.search), (false, true));
    drop((batch, search));
    Ok(())
}

#[test]
fn more_calls_waiting_than_the_most_pending_are_crowded() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let mut waiting = Vec::new();
    for _ in 0..MOST_PENDING {
        waiting.push(model.submit(vec![vec![1]], Urgency::Search)?);
    }
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let over = model.submit(vec![vec![1]], Urgency::Search).err();
    assert_eq!(over, Some(WorkerFault::Crowded));
    assert_eq!(WorkerFault::Crowded.to_string(), CROWDED);
    drop(waiting);
    Ok(())
}

#[test]
fn what_waits_is_told_again_only_when_its_units_or_worth_change() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let owed =
        |units: u64, worth: f64| WorkOwed { units, worth, head: 0.5, waited: Duration::from_millis(1500), by: 1 };
    model.owe(owed(10, 2.0));
    model.owe(WorkOwed { head: 0.25, waited: Duration::from_secs(9), ..owed(10, 2.0) });
    model.owe(owed(11, 2.0));
    model.owe(owed(11, 3.0));
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let waits =
        |units: u64, worth: f64| EngineAsk::Waits(WorkWaits { model: 1, units, worth, head: 0.5, waited_ms: 1500 });
    for expected in [waits(10, 2.0), waits(11, 2.0), waits(11, 3.0)] {
        assert_eq!(agent.asked()?, expected);
    }
    rig.agents.seek(&[1]);
    assert_eq!(agent.asked()?, EngineAsk::Sought { models: vec![1] });
    Ok(())
}

#[test]
fn what_waits_for_a_model_that_is_not_used_is_not_told() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 5);
    model.owe(WorkOwed { units: 1, worth: 1.0, head: 1.0, waited: Duration::ZERO, by: 1 });
    rig.agents.seek(&[5]);
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    assert_eq!(agent.asked()?, EngineAsk::Sought { models: vec![5] });
    assert_eq!(model.write(crate::rig::asked_crop(1)?).err(), Some(WorkerFault::Crowded));
    Ok(())
}

#[test]
fn a_seam_tells_what_its_model_is() {
    let (_desk, rig) = alone();
    assert_eq!(decoder(&rig.agents, 1).told(), told());
    assert_eq!(outliner(&rig.agents, 1).told(), told());
}

#[test]
fn a_batch_of_more_rows_than_the_model_is_told_to_take_has_no_room() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let two = vec![vec![1], vec![2]];
    assert_eq!(model.submit(two.clone(), Urgency::Bulk).err(), Some(WorkerFault::Crowded));
    let search = model.submit(two, Urgency::Search)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    assert!(agent.call()?.head.search);
    drop(search);
    Ok(())
}

#[test]
fn a_model_that_is_renewed_tells_every_joined_agent_its_number() -> Tested {
    let (first, one) = host("first");
    let (second, two) = host("second");
    let rig = rig(vec![one, two], vec![used(1), used(2)]);
    let model = decoder(&rig.agents, 2);
    let ends = rig.connected(&[&first, &second], &[used(1), used(2)])?;
    model.retire();
    for mut agent in ends {
        assert_eq!(agent.asked()?, EngineAsk::Renew { model: 2 });
    }
    Ok(())
}

#[test]
fn a_model_that_is_renewed_joins_no_agent_that_is_not_joined() {
    let (desk, rig) = alone();
    decoder(&rig.agents, 1).retire();
    assert_eq!(desk.joins(), 0);
}
