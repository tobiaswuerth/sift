use sift_core::hash::checksum;
use sift_encode::{ModelSeam, WorkerFault};
use sift_proto::agent::{AgentSign, AgentTold, MachineState, ModelLoading};
use sift_proto::calls::AnswerWork;
use sift_testkit::seeded::Seeded;

use crate::rig::{HANG, Tested, alone, decoder, facts, text, used, write, written};

const ROUNDS: u64 = 40;
const SEED: u64 = 4_711;

fn framed(body: &[u8]) -> Vec<u8> {
    let mut bytes = u64::try_from(body.len()).unwrap_or(0).to_le_bytes().to_vec();
    bytes.extend(checksum(body).to_le_bytes());
    bytes.extend(body);
    bytes
}

fn damaged(random: &mut Seeded) -> Vec<u8> {
    let length = usize::try_from(random.below(48)).unwrap_or(0).saturating_add(1);
    let mut body = random.bytes(length);
    if random.below(2) == 0 {
        if let Some(tag) = body.first_mut() {
            *tag = 21_u8.saturating_add(u8::try_from(random.below(7)).unwrap_or(0));
        }
        framed(&body)
    } else {
        body
    }
}

#[test]
fn damaged_bytes_from_an_agent_fail_the_call_and_the_next_one_joins_anew() -> Tested {
    let mut drawn = Seeded::new(SEED);
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    for _ in 0..ROUNDS {
        let pending = write(&model, 1)?;
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        agent.call()?;
        agent.say_bytes(damaged(&mut drawn));
        agent.cut();
        assert!(pending.arrived(HANG));
        let fault = pending.finish();
        assert!(matches!(fault, Err(WorkerFault::Ended(_) | WorkerFault::Refused(_))), "{fault:?}");
    }
    Ok(())
}

fn wild(drawn: &mut Seeded) -> AgentTold {
    let model = u32::try_from(drawn.below(4)).unwrap_or(0).saturating_add(1);
    let number = |random: &mut Seeded| if random.below(3) == 0 { u64::MAX } else { random.below(3) };
    match drawn.below(8) {
        0 => {
            let (size, rows) = (number(drawn), u32::try_from(number(drawn)).unwrap_or(u32::MAX));
            facts(model, size, rows, u32::try_from(number(drawn)).unwrap_or(u32::MAX))
        }
        1 => {
            let loading =
                ModelLoading { model, step: u32::MAX, steps: 0, spent_ms: number(drawn), usual_ms: number(drawn) };
            AgentTold::Sign(AgentSign { calls: Vec::new(), loading: vec![loading] })
        }
        2 => AgentTold::State(MachineState { devices: Vec::new(), hostings: Vec::new() }),
        3 => AgentTold::Joined { version: u32::MAX, devices: Vec::new() },
        5 => AgentTold::Crowded { call: number(drawn).saturating_add(1000) },
        6 => {
            let call = number(drawn).saturating_add(1000);
            AgentTold::Unable { call, model: model.saturating_add(100), reason: "nowhere".to_owned() }
        }
        4 => {
            let work = AnswerWork::Scores { values: vec![f32::NAN] };
            let id = number(drawn).saturating_add(1000);
            AgentTold::Answer(sift_proto::calls::ModelAnswer { id, micros: number(drawn), work })
        }
        _ => AgentTold::Failed { call: 0, model: model.saturating_add(100), reason: String::new() },
    }
}

#[test]
fn wild_messages_of_an_agent_leave_a_shape_of_at_least_one_and_the_call_answered() -> Tested {
    let mut drawn = Seeded::new(SEED);
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let mut agent = None;
    for round in 0..ROUNDS {
        let pending = write(&model, 1)?;
        if agent.is_none() {
            agent.insert(desk.next()?).assert_joining(&[used(1)])?;
        }
        let end = agent.as_mut().ok_or("an agent")?;
        let id = end.call()?.head.id;
        for _ in 0..=drawn.below(4) {
            end.say(&wild(&mut drawn))?;
        }
        let said = format!("round {round}");
        end.answer(id, written(&said))?;
        assert_eq!(pending.finish(), Ok(text(&said)));
        let shape = model.standing().shape;
        assert!(shape.size >= 1 && shape.rows >= 1, "{shape:?}");
    }
    assert_eq!(desk.joins(), 1);
    Ok(())
}
