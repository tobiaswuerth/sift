use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_encode::{Bell, ModelSeam, Submitted};
use sift_testkit::clock::until;

use crate::rig::{Tested, alone, decoder, facts, used, write, written};

fn bell() -> (Arc<AtomicU64>, Bell) {
    let rung = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&rung);
    let count = move || {
        counted.fetch_add(1, Ordering::SeqCst);
    };
    (rung, Arc::new(count))
}

#[test]
fn a_bell_rings_once_when_its_answer_comes_and_at_once_for_one_that_came() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let (rung, bell) = bell();
    first.ring(&bell);
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.say(&facts(1, 8, 8, 4))?;
    until(|| model.standing().shape.rows == 8);
    assert_eq!(rung.load(Ordering::SeqCst), 0, "no answer came");
    let second = write(&model, 2)?;
    agent.answer(id, written("amber"))?;
    until(|| rung.load(Ordering::SeqCst) > 0);
    let next = agent.call()?.head.id;
    agent.answer(next, written("hazel"))?;
    until(|| second.arrived(Duration::ZERO));
    assert_eq!(rung.load(Ordering::SeqCst), 1);
    first.ring(&bell);
    second.ring(&bell);
    assert_eq!(rung.load(Ordering::SeqCst), 3, "both answers are there already");
    Ok(())
}

#[test]
fn a_bell_rings_when_the_agent_is_gone_and_for_an_answer_that_needs_no_agent() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let call = write(&model, 1)?;
    let (rung, bell) = bell();
    call.ring(&bell);
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    agent.say_bytes(vec![0xff; 16]);
    until(|| rung.load(Ordering::SeqCst) == 1);
    assert!(call.arrived(Duration::ZERO));
    Submitted::new(|| Ok(1_u32)).ring(&bell);
    assert_eq!(rung.load(Ordering::SeqCst), 2);
    Ok(())
}
