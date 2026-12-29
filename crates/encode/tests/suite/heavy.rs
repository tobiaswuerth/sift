use crate::rig::{Door, Tested, decoder, text, write, written};
use crate::waits::{linked, watched};

#[test]
fn a_call_answered_after_a_quiet_second_is_given_its_answer() -> Tested {
    let watched = watched(Door::default());
    let mut agent = linked(&watched)?;
    let model = decoder(&watched.kept.agents, 1);
    let pending = write(&model, 1)?;
    let call = agent.call()?.head.id;
    watched.clock.arm(1, move || {
        let _said = agent.answer(call, written("basalt"));
    });
    assert_eq!(pending.finish()?, text("basalt"));
    Ok(())
}
