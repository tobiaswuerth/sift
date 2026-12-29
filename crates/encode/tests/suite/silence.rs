use std::time::Duration;

use sift_core::held::Asker;
use sift_encode::{ASKER_LEFT, CallShape, Encoder, LOADS_LONG, ModelSeam, Urgency, WorkerFault};
use sift_proto::asks::EngineAsk;
use sift_testkit::seeded::Seeded;

use crate::calls::worded;
use crate::rig::{
    SILENCE, SILENT, Tested, alone, decoder, facts, loading_for, loading_sign, text, used, write, written,
};
use crate::standby::unable;
use crate::unable::{Joined, Searched, joined};

const ALMOST: Duration = Duration::from_millis(9_999);
const SEED: u64 = 0x5eed_0749;
const ORDERS: u32 = 24;

#[test]
fn a_call_with_no_sign_for_ten_seconds_fails_and_is_asked_anew() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    rig.clock.advance(ALMOST);
    assert!(!pending.arrived(Duration::ZERO));
    rig.clock.advance(Duration::from_millis(1));
    assert!(pending.arrived(Duration::ZERO));
    assert_eq!(pending.finish(), Err(WorkerFault::Ended(SILENT.to_owned())));
    let again = write(&model, 1)?;
    let mut anew = desk.next()?;
    anew.assert_joining(&[used(1)])?;
    let id = anew.call()?.head.id;
    anew.answer(id, written("amber"))?;
    assert_eq!(again.finish()?, text("amber"));
    Ok(())
}

#[test]
fn a_sign_keeps_a_call_waiting() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    rig.clock.advance(ALMOST);
    agent.say(&loading_sign(1))?;
    agent.say(&facts(1, 8, 8, 2))?;
    sift_testkit::clock::until(|| model.standing().shape == CallShape { size: 8, rows: 8 });
    rig.clock.advance(ALMOST);
    assert!(!pending.arrived(Duration::ZERO));
    rig.clock.advance(Duration::from_millis(1));
    assert!(pending.arrived(Duration::ZERO));
    Ok(())
}

#[test]
fn a_call_after_a_long_rest_has_ten_seconds_before_it() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    drop(first);
    assert_eq!(agent.asked()?, EngineAsk::Withdraw { id: 1 });
    rig.clock.advance(SILENCE.saturating_mul(360));
    let second = write(&model, 2)?;
    rig.clock.advance(ALMOST);
    assert!(!second.arrived(Duration::ZERO));
    assert_eq!(desk.joins(), 1);
    Ok(())
}

#[test]
fn a_searchs_call_gives_up_and_is_withdrawn_once_its_model_has_loaded_for_over_twice_its_usual_time() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.say(&loading_for(1, 8_001))?;
    assert_eq!(pending.timely(Urgency::Search, &Asker::default()), Err(WorkerFault::NotNow(LOADS_LONG.to_owned())));
    assert_eq!(agent.asked()?, EngineAsk::Withdraw { id });
    Ok(())
}

#[test]
fn a_searchs_call_waits_for_a_model_that_loads_within_twice_its_usual_time_and_other_work_waits_whatever_it_takes()
-> Tested {
    for (urgency, spent_ms) in [(Urgency::Search, 8_000), (Urgency::Bulk, 80_000)] {
        let (desk, rig) = alone();
        let model = decoder(&rig.agents, 1);
        let pending = write(&model, 1)?;
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        let id = agent.call()?.head.id;
        agent.say(&loading_for(1, spent_ms))?;
        agent.answer(id, written("amber"))?;
        assert_eq!(pending.timely(urgency, &Asker::default())?, text("amber"));
    }
    Ok(())
}

#[test]
fn a_search_sent_on_to_an_agent_whose_model_loads_for_over_twice_its_usual_time_gives_up_there_too() -> Tested {
    let Joined { rig, ends: [mut one, mut other] } = joined(["first", "second"])?;
    let (_folder, model) = worded(&rig)?;
    let pending = model.submit(vec![vec![1]], Urgency::Search)?;
    let found = std::thread::scope(|scope| -> Result<Searched, Box<dyn std::error::Error>> {
        let finishing = scope.spawn(move || pending.timely(Urgency::Search, &Asker::default()));
        let call = one.call()?;
        unable(&one, call.head.id, "the card is too small")?;
        let again = other.call()?;
        other.say(&loading_for(1, 8_001))?;
        let found = finishing.join().map_err(|_broke| "the search broke")?;
        assert_eq!(other.asked()?, EngineAsk::Withdraw { id: again.head.id });
        Ok(found)
    })?;
    assert_eq!(found, Err(WorkerFault::NotNow(LOADS_LONG.to_owned())));
    Ok(())
}

fn gone() -> WorkerFault {
    WorkerFault::NotNow(ASKER_LEFT.to_owned())
}

#[test]
fn a_searchs_call_whose_model_loads_ends_once_its_asker_leaves_and_the_agent_is_told_to_withdraw_it() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let id = agent.call()?.head.id;
    agent.say(&loading_for(1, 2_000))?;
    let asker = Asker::default();
    let found = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let waiting = asker.clone();
        let finishing = scope.spawn(move || pending.timely(Urgency::Search, &waiting));
        asker.leave();
        Ok(finishing.join().map_err(|_broke| "the search broke")?)
    })?;
    assert_eq!(found, Err(gone()));
    assert_eq!(agent.asked()?, EngineAsk::Withdraw { id });
    Ok(())
}

#[test]
fn a_searchs_call_whose_asker_stays_is_answered_and_bulk_work_is_answered_though_its_asker_left() -> Tested {
    for (urgency, left) in [(Urgency::Search, false), (Urgency::Bulk, true)] {
        let (desk, rig) = alone();
        let model = decoder(&rig.agents, 1);
        let pending = write(&model, 1)?;
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        let id = agent.call()?.head.id;
        let asker = Asker::default();
        if left {
            asker.leave();
        }
        let found = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
            let waiting = asker.clone();
            let finishing = scope.spawn(move || pending.timely(urgency, &waiting));
            agent.answer(id, written("amber"))?;
            Ok(finishing.join().map_err(|_broke| "the call broke")?)
        })?;
        assert_eq!(found, Ok(text("amber")), "{urgency:?}");
    }
    Ok(())
}

#[test]
fn a_searchs_call_ends_once_with_its_answer_or_with_its_asker_gone_in_any_order_of_the_two() -> Tested {
    let mut rng = Seeded::new(SEED);
    for case in 0..ORDERS {
        let (leaves, answers) = match rng.below(3) {
            0 => (true, false),
            1 => (false, true),
            _ => (true, true),
        };
        let leave_first = rng.below(2) == 0;
        let (desk, rig) = alone();
        let model = decoder(&rig.agents, 1);
        let pending = write(&model, 1)?;
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        let id = agent.call()?.head.id;
        let asker = Asker::default();
        let found = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
            let waiting = asker.clone();
            let finishing = scope.spawn(move || pending.timely(Urgency::Search, &waiting));
            if leaves && leave_first {
                asker.leave();
            }
            if answers {
                agent.answer(id, written("amber"))?;
            }
            if leaves && !leave_first {
                asker.leave();
            }
            Ok(finishing.join().map_err(|_broke| "the call broke")?)
        })?;
        let answered = answers && found == Ok(text("amber"));
        let withdrawn = leaves && found == Err(gone());
        assert!(answered || withdrawn, "case {case}: {found:?}");
    }
    Ok(())
}
