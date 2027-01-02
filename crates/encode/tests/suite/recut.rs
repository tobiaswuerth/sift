use sift_core::held::Asker;
use sift_encode::models::LinkedModel;
use sift_encode::words::RowWords;
use sift_encode::{ASKER_LEFT, ModelSeam, Urgency, WorkerFault, scores, vectors};
use sift_proto::agent::AgentTold;
use sift_proto::calls::{AnswerWork, CallWork, ModelCall};
use sift_proto::lengths::RowLengths;
use sift_testkit::clock::until;

use crate::calls::worded;
use crate::rig::{AgentEnd, Tested, alone, facts, used};
use crate::standby::{Pair, two, unable};

const WHOLE: u32 = 65_536;
const PAIRS: u16 = 100;
const STEPPED: RowLengths = RowLengths { most: 16, step: 8, parts: 32 };

fn of_steps(rows: u32) -> AgentTold {
    let told = facts(1, 1 << 20, rows, 4);
    let AgentTold::Facts { model, facts, size, ahead } = told else { return told };
    let facts = sift_proto::worker::ModelFacts { lengths: STEPPED, ..facts };
    AgentTold::Facts { model, facts, size, ahead }
}

fn rows(count: u16) -> Vec<Vec<u32>> {
    (1..=count).map(|number| vec![u32::from(number); 1 + usize::from(number % 7)]).collect()
}

fn numbered(rows: &[Vec<u32>]) -> Vec<f32> {
    let first = |row: &Vec<u32>| row.first().and_then(|number| u16::try_from(*number).ok());
    rows.iter().filter_map(first).map(f32::from).collect()
}

fn directed(rows: &[Vec<u32>]) -> Vec<Vec<f32>> {
    let vector = |number: f32| vec![(number / 100.0).cos(), (number / 100.0).sin(), 0.0];
    numbered(rows).into_iter().map(vector).collect()
}

fn answered(agent: &AgentEnd, call: &ModelCall) -> Result<usize, Box<dyn std::error::Error>> {
    let (rows, work) = match &call.work {
        CallWork::Rank { pairs } => (pairs, AnswerWork::Scores { values: numbered(pairs) }),
        CallWork::Encode { rows } => (rows, AnswerWork::Vectors { width: 3, values: directed(rows).concat() }),
        CallWork::Outline { .. } | CallWork::Read { .. } | CallWork::Describe { .. } => {
            return Err("a call of rows was expected".into());
        }
    };
    agent.answer(call.head.id, work)?;
    Ok(rows.len())
}

fn refused_whole(agent: &mut AgentEnd, asked: u16, now: &AgentTold) -> Tested {
    let whole = agent.call()?;
    assert_eq!(whole.work.pieces(), u32::from(asked));
    agent.say(now)?;
    agent.say(&AgentTold::Crowded { call: whole.head.id })
}

fn ranked(model: &LinkedModel<RowWords>) -> Result<Vec<f32>, WorkerFault> {
    scores(model, rows(PAIRS), Urgency::Search, &Asker::default())
}

#[test]
fn a_question_is_ranked_though_its_model_left_for_a_form_of_fewer_rows_since_the_engine_heard_of_it() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let mut agent = rig.connected(&[&desk], &[used(1)])?.into_iter().next().ok_or("an agent")?;
    agent.say(&of_steps(WHOLE))?;
    until(|| model.standing().shape.rows == WHOLE);
    let found = std::thread::scope(|scope| {
        let asking = scope.spawn(|| ranked(&model));
        refused_whole(&mut agent, PAIRS, &facts(1, 8, 20, 4))?;
        for _ in 0..5 {
            let call = agent.call()?;
            assert_eq!(answered(&agent, &call)?, 20);
        }
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(found, Ok(numbered(&rows(PAIRS))));
    Ok(())
}

#[test]
fn pairs_are_cut_to_twenty_a_call_or_to_what_a_smaller_form_takes() -> Tested {
    for (takes, wanted) in [(8, [vec![8; 12], vec![4]].concat()), (64, vec![20; 5])] {
        let (desk, rig) = alone();
        let (_folder, model) = worded(&rig)?;
        let mut agent = rig.connected(&[&desk], &[used(1)])?.into_iter().next().ok_or("an agent")?;
        agent.say(&of_steps(WHOLE))?;
        until(|| model.standing().shape.rows == WHOLE);
        let found = std::thread::scope(|scope| {
            let asking = scope.spawn(|| ranked(&model));
            refused_whole(&mut agent, PAIRS, &facts(1, 8, takes, 4))?;
            for size in wanted {
                let call = agent.call()?;
                assert_eq!(answered(&agent, &call)?, size, "a form of {takes} rows");
            }
            Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
        })?;
        assert_eq!(found, Ok(numbered(&rows(PAIRS))));
    }
    Ok(())
}

#[test]
fn a_question_that_is_crowded_out_before_anything_is_known_of_its_model_is_told_so() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let mut agent = rig.connected(&[&desk], &[used(1)])?.into_iter().next().ok_or("an agent")?;
    let found = std::thread::scope(|scope| {
        let asking = scope.spawn(|| scores(&model, rows(20), Urgency::Search, &Asker::default()));
        let call = agent.call()?;
        assert_eq!(call.work.pieces(), 20);
        agent.say(&AgentTold::Crowded { call: call.head.id })?;
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(found, Err(WorkerFault::Crowded));
    Ok(())
}

#[test]
fn whoever_leaves_while_the_parts_of_a_question_are_out_is_let_go_at_once() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let mut agent = rig.connected(&[&desk], &[used(1)])?.into_iter().next().ok_or("an agent")?;
    agent.say(&of_steps(WHOLE))?;
    until(|| model.standing().shape.rows == WHOLE);
    let asker = Asker::default();
    let found = std::thread::scope(|scope| {
        let asking = scope.spawn(|| scores(&model, rows(PAIRS), Urgency::Search, &asker));
        refused_whole(&mut agent, PAIRS, &facts(1, 8, 20, 4))?;
        agent.call()?;
        asker.leave();
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(found, Err(WorkerFault::NotNow(ASKER_LEFT.to_owned())));
    Ok(())
}

#[test]
fn a_form_that_has_shrunk_once_more_is_asked_in_still_smaller_calls() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let mut agent = rig.connected(&[&desk], &[used(1)])?.into_iter().next().ok_or("an agent")?;
    agent.say(&of_steps(64))?;
    until(|| model.standing().shape.rows == 64);
    let found = std::thread::scope(|scope| {
        let asking = scope.spawn(|| vectors(&model, rows(30), Urgency::Search, &Asker::default()));
        refused_whole(&mut agent, 30, &facts(1, 8, 20, 4))?;
        let (first, second) = (agent.call()?, agent.call()?);
        assert_eq!([first.work.pieces(), second.work.pieces()], [20, 10]);
        agent.say(&facts(1, 8, 8, 4))?;
        agent.say(&AgentTold::Crowded { call: first.head.id })?;
        answered(&agent, &second)?;
        let mut sizes = Vec::new();
        for _ in 0..3 {
            let call = agent.call()?;
            sizes.push(answered(&agent, &call)?);
        }
        assert_eq!(sizes, [8, 8, 4]);
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(found, Ok(directed(&rows(30))));
    Ok(())
}

#[test]
fn a_question_that_moves_to_another_agent_is_cut_by_what_that_one_takes() -> Tested {
    let Pair { rig, mut one, mut other } = two()?;
    let (_folder, model) = worded(&rig)?;
    one.say(&of_steps(WHOLE))?;
    until(|| model.standing().shape.rows == WHOLE);
    let found = std::thread::scope(|scope| {
        let asking = scope.spawn(|| ranked(&model));
        let first = one.call()?;
        assert_eq!(first.work.pieces(), u32::from(PAIRS));
        unable(&one, first.head.id, "the card is put aside")?;
        refused_whole(&mut other, PAIRS, &facts(1, 8, 20, 4))?;
        for _ in 0..5 {
            let call = other.call()?;
            assert_eq!(answered(&other, &call)?, 20);
        }
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(found, Ok(numbered(&rows(PAIRS))));
    Ok(())
}

#[test]
fn a_question_is_cut_by_the_agent_that_gets_it_and_not_by_one_that_was_never_asked() -> Tested {
    let Pair { rig, one, mut other } = two()?;
    let (_folder, model) = worded(&rig)?;
    other.say(&of_steps(WHOLE))?;
    until(|| model.standing().searched.rows == WHOLE);
    assert_eq!(model.standing().shape.rows, 1, "bulk work goes to the agent of which nothing is known yet");
    let found = std::thread::scope(|scope| {
        let asking = scope.spawn(|| ranked(&model));
        let call = other.call()?;
        assert_eq!(answered(&other, &call)?, usize::from(PAIRS));
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(found, Ok(numbered(&rows(PAIRS))));
    let phrased = std::thread::scope(|scope| {
        let asking = scope.spawn(|| vectors(&model, rows(20), Urgency::Search, &Asker::default()));
        let call = other.call()?;
        assert_eq!(answered(&other, &call)?, 20);
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(phrased, Ok(directed(&rows(20))));
    drop(one);
    Ok(())
}

#[test]
fn a_question_that_is_crowded_out_by_a_full_line_is_told_so_and_not_asked_again() -> Tested {
    let (desk, rig) = alone();
    let (_folder, model) = worded(&rig)?;
    let mut agent = rig.connected(&[&desk], &[used(1)])?.into_iter().next().ok_or("an agent")?;
    agent.say(&of_steps(WHOLE))?;
    until(|| model.standing().shape.rows == WHOLE);
    let found = std::thread::scope(|scope| {
        let asking = scope.spawn(|| ranked(&model));
        refused_whole(&mut agent, PAIRS, &of_steps(u32::from(PAIRS)))?;
        Ok::<_, Box<dyn std::error::Error>>(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    assert_eq!(found, Err(WorkerFault::Crowded));
    Ok(())
}
