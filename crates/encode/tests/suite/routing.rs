use std::time::Duration;

use sift_encode::models::{LinkedModel, ModelAt};
use sift_encode::words::RowWords;
use sift_encode::{CROWDED, Decoder, Encoder, ModelSeam, Urgency, WorkOwed, WorkerFault};
use sift_proto::asks::EngineAsk;

use crate::rig::{
    AgentEnd, Door, Host, Rig, Tested, asked_crop, decoder, facts, host, outline, outliner, pages, rig, told, used,
    write,
};
use crate::words::row_words;

#[derive(Clone, Copy)]
enum Away {
    First,
    Second,
}

fn pair() -> (Host, Host, Rig) {
    let (first, one) = host("first");
    let (second, two) = host("second");
    (first, second, rig(vec![one, two], vec![used(1)]))
}

fn worded(rig: &Rig) -> Result<(tempfile::TempDir, LinkedModel<RowWords>), Box<dyn std::error::Error>> {
    let (folder, words) = row_words("", "")?;
    Ok((folder, ModelAt::new(std::sync::Arc::clone(&rig.agents), 1, told()).doing(words)))
}

fn both(rig: &Rig, first: &Host, second: &Host) -> Result<(AgentEnd, AgentEnd), Box<dyn std::error::Error>> {
    let mut ends = rig.connected(&[first, second], &[used(1)])?.into_iter();
    Ok((ends.next().ok_or("the first")?, ends.next().ok_or("the second")?))
}

fn joined(desk: &Host) -> Result<AgentEnd, Box<dyn std::error::Error>> {
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    Ok(agent)
}

#[test]
fn a_batch_the_first_has_no_room_for_goes_to_the_second_and_a_third_is_crowded() -> Tested {
    let (first, second, rig) = pair();
    let model = outliner(&rig.agents, 1);
    let mut ends = both(&rig, &first, &second)?;
    let one = outline(&model)?;
    let two = outline(&model)?;
    ends.0.call()?;
    ends.1.call()?;
    assert_eq!(outline(&model).err().map(|fault| fault.to_string()), Some(WorkerFault::Crowded.to_string()));
    drop((one, two));
    Ok(())
}

#[test]
fn work_goes_to_the_agent_that_ends_it_soonest_and_waits_for_the_faster_one() -> Tested {
    let (first, second, rig) = pair();
    let model = outliner(&rig.agents, 1);
    let (mut slower, mut faster) = both(&rig, &first, &second)?;
    let slow = outline(&model)?;
    let fast = outline(&model)?;
    let (one, two) = (slower.call()?.head.id, faster.call()?.head.id);
    rig.clock.advance(Duration::from_secs(1));
    faster.answer(two, pages())?;
    fast.finish()?;
    rig.clock.advance(Duration::from_secs(8));
    slower.answer(one, pages())?;
    slow.finish()?;
    let third = outline(&model)?;
    assert!(!faster.call()?.head.search);
    assert_eq!(outline(&model).err().map(|fault| fault.to_string()), Some(WorkerFault::Crowded.to_string()));
    model.owe(WorkOwed { units: 100, worth: 1.0, head: 1.0, waited: Duration::ZERO, by: 1 });
    for agent in [&mut slower, &mut faster] {
        assert!(matches!(agent.asked()?, EngineAsk::Waits(waits) if waits.units == 100));
    }
    let fourth = outline(&model)?;
    assert_eq!(slower.call()?.head.id, 2);
    drop((third, fourth));
    Ok(())
}

#[test]
fn a_call_goes_to_an_agent_whose_model_takes_it() -> Tested {
    let (first, second, rig) = pair();
    let (_folder, model) = worded(&rig)?;
    let (mut small, mut large) = both(&rig, &first, &second)?;
    small.say(&facts(1, 64, 2, 2))?;
    large.say(&facts(1, 64, 4, 2))?;
    rig.fence(&mut [&mut small, &mut large])?;
    let three = model.submit(vec![vec![1], vec![2], vec![3]], Urgency::Bulk)?;
    assert_eq!(large.call()?.head.model, 1);
    drop(three);
    Ok(())
}

#[test]
fn a_search_goes_to_the_agent_where_the_model_stands() -> Tested {
    let (first, second, rig) = pair();
    let (_folder, model) = worded(&rig)?;
    let (mut cold, mut standing) = both(&rig, &first, &second)?;
    standing.say(&facts(1, 32, 8, 2))?;
    rig.fence(&mut [&mut cold, &mut standing])?;
    let search = model.submit(vec![vec![2]], Urgency::Search)?;
    assert!(standing.call()?.head.search);
    drop(search);
    Ok(())
}

#[test]
fn calls_go_to_the_agent_that_is_reached_while_another_is_away() -> Tested {
    let (first, second, rig) = pair();
    let lost = WorkerFault::Unreachable("first.example does not answer".to_owned());
    first.set(Door { unreachable: Some(lost), ..Door::default() });
    let model = decoder(&rig.agents, 1);
    let (_folder, encoder) = worded(&rig)?;
    let batch = write(&model, 1)?;
    let search = encoder.submit(vec![vec![1]], Urgency::Search)?;
    let mut reached = joined(&second)?;
    assert_eq!((reached.call()?.head.search, reached.call()?.head.search), (false, true));
    drop((batch, search));
    Ok(())
}

fn faulted(model: &LinkedModel<RowWords>, urgency: Urgency) -> Option<WorkerFault> {
    model.submit(vec![vec![1]], urgency).err()
}

#[test]
fn with_one_agent_that_is_away_its_own_words_are_told_as_unreachable() -> Tested {
    let faults = [
        WorkerFault::Unreachable("desk.example does not answer".to_owned()),
        WorkerFault::Ended("the desk ended".to_owned()),
        WorkerFault::Refused("the token is wrong".to_owned()),
        WorkerFault::Crowded,
    ];
    for fault in faults {
        let (desk, site) = host("desk");
        desk.set(Door { unreachable: Some(fault.clone()), ..Door::default() });
        let rig = rig(vec![site], vec![used(1)]);
        let told = WorkerFault::Unreachable(fault.to_string());
        assert_eq!(decoder(&rig.agents, 1).write(asked_crop(1)?).err(), Some(told));
    }
    Ok(())
}

#[test]
fn with_several_agents_all_away_each_is_named_with_its_fault_in_their_order() -> Tested {
    let (first, one) = host("first");
    let (second, two) = host("second");
    let (third, three) = host("third");
    first.set(Door { unreachable: Some(WorkerFault::Refused("the token is wrong".to_owned())), ..Door::default() });
    second.set(Door { unreachable: Some(WorkerFault::Ended("it ended".to_owned())), ..Door::default() });
    third.set(Door { unreachable: Some(WorkerFault::Crowded), ..Door::default() });
    let rig = rig(vec![one, two, three], vec![used(1)]);
    let (_folder, model) = worded(&rig)?;
    let said = format!("first: the token is wrong; second: it ended; third: {CROWDED}");
    for urgency in [Urgency::Bulk, Urgency::Search] {
        assert_eq!(faulted(&model, urgency), Some(WorkerFault::Unreachable(said.clone())));
    }
    Ok(())
}

#[test]
fn a_joined_agent_without_room_is_crowded_whatever_the_other_says() -> Tested {
    for away_first in [Away::First, Away::Second] {
        let (first, second, rig) = pair();
        let lost = WorkerFault::Refused("the token is wrong".to_owned());
        let (gone, kept) = match away_first {
            Away::First => (&first, &second),
            Away::Second => (&second, &first),
        };
        gone.set(Door { unreachable: Some(lost), ..Door::default() });
        let model = decoder(&rig.agents, 1);
        let taken = write(&model, 1)?;
        let mut reached = joined(kept)?;
        reached.call()?;
        assert_eq!(model.write(asked_crop(2)?).err(), Some(WorkerFault::Crowded));
        drop(taken);
    }
    Ok(())
}
