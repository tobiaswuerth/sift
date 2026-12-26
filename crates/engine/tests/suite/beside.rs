use std::sync::Arc;
use std::time::Duration;

use sift_engine::access::{Granted, Rights};
use sift_engine::call::{Call, Searched};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::reply::{Documents, LeftUndone, Missed, Reply};
use sift_search::answer::{Answer, LATE};
use sift_testkit::clock::until;

use crate::fakes::Scripted;
use crate::remote::{answering, hit, reading_reply, teamed};
use crate::rig::{Tested, places, reading, searched, searching};
use crate::tokens::granted;

const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";
const PLACED: &str = "/vault/store/0.text: another program holds it";

fn answer_to(engine: &Engine, call: &Call, reach: &Granted) -> Result<Answer, Box<dyn std::error::Error>> {
    let Reply::Answer(answer) = call_with(engine, call, reach)? else { return Err("no answer".into()) };
    Ok(answer)
}

fn filtered(filter: &str, collections: &[&str]) -> Call {
    Call::Search(Searched { filter: Some(filter.to_owned()), ..searched(&["wireguard"], collections, 4_000) })
}

#[test]
fn what_another_engine_notes_reaches_a_token_in_a_sentence_of_this_one() -> Tested {
    let far = answering(Answer {
        hits: vec![hit("shared/x.md:1-2", "wireguard", &[])],
        partial: Some(format!("shared was left out: {PLACED}")),
        ..Answer::default()
    });
    let (rig, engine) = teamed(far)?;
    let reach = granted(&rig, "wide", &["team"], Rights { sync: false })?;
    let asked = searching(&["wireguard"], &["team"], 4_000);
    let told = answer_to(&engine, &asked, &reach)?;
    assert_eq!(places(&told), ["team/x.md:1-2"]);
    let sentence = "team was answered with a note where it is served: whoever runs that sift can see it";
    assert_eq!(told.partial.as_deref(), Some(sentence));
    let own = answer_to(&engine, &asked, &Granted::Everything)?;
    assert_eq!(own.partial, Some(format!("team: shared was left out: {PLACED}")));
    Ok(())
}

#[test]
fn a_token_is_told_that_another_engine_ran_out_of_time_beside_what_else_it_noted() -> Tested {
    let more = format!("shared was left out: {PLACED}");
    let sentence = "team was answered with a note where it is served: whoever runs that sift can see it";
    let unmeant = "meaning was left out, as the time ran out before the model answered";
    let unranked = "the hits were not ranked by the model, as the time ran out before it answered";
    for (noted, told) in [
        (LATE.to_owned(), format!("team: {LATE}")),
        (format!("{more}; {LATE}"), format!("team: {LATE}; {sentence}")),
        (unmeant.to_owned(), format!("team: {unmeant}")),
        (format!("{unranked}; {more}"), format!("team: {unranked}; {sentence}")),
        (format!("{unmeant}; {LATE}"), format!("team: {LATE}; team: {unmeant}")),
    ] {
        let (rig, engine) = teamed(answering(Answer { partial: Some(noted), ..Answer::default() }))?;
        let reach = granted(&rig, "wide", &["team"], Rights { sync: false })?;
        let answer = answer_to(&engine, &searching(&["wireguard"], &["team"], 4_000), &reach)?;
        assert_eq!(answer.partial, Some(told));
    }
    Ok(())
}

#[test]
fn why_another_engine_could_not_read_or_search_is_not_repeated_to_a_token() -> Tested {
    let missed = Missed { pointer: "shared/a.md".to_owned(), reason: PLACED.to_owned() };
    let failing = [
        reading_reply(Documents { failed: vec![missed], ..Documents::default() }),
        Scripted::new(|_, _| Err(Fault::Misasked(PLACED.to_owned()))),
    ];
    for far in failing {
        let (rig, engine) = teamed(Arc::clone(&far))?;
        let reach = granted(&rig, "wide", &["team"], Rights { sync: false })?;
        for (caller, reason) in [(&reach, UNTOLD), (&Granted::Everything, PLACED)] {
            let Reply::Documents(read) = call_with(&engine, &reading(&["team/a.md"], 1_000), caller)? else {
                return Err("no read".into());
            };
            assert_eq!(read.failed.iter().map(|one| one.reason.as_str()).collect::<Vec<_>>(), [reason]);
        }
    }
    let (rig, engine) = teamed(Scripted::new(|_, _| Err(Fault::Misasked(PLACED.to_owned()))))?;
    let reach = granted(&rig, "wide", &["team"], Rights { sync: false })?;
    let told = answer_to(&engine, &searching(&["wireguard"], &["team"], 4_000), &reach)?;
    assert_eq!(told.partial, Some(format!("team was left out: {UNTOLD}")));
    Ok(())
}

#[test]
fn a_filter_on_a_field_that_only_another_engine_holds_keeps_its_answers() -> Tested {
    let far = answering(Answer { hits: vec![hit("shared/x.md:1-2", "wireguard", &[])], ..Answer::default() });
    let (_rig, engine) = teamed(far)?;
    let found = answer_to(&engine, &filtered("year = 2020", &[]), &Granted::Everything)?;
    assert_eq!(places(&found), ["team/x.md:1-2"]);
    assert_eq!(found.partial.as_deref(), Some("notes holds no field `year`"));
    let shown = Searched { fields: vec!["year".to_owned()], ..searched(&["wireguard"], &[], 4_000) };
    let listed = answer_to(&engine, &Call::Search(shown), &Granted::Everything)?;
    let told = "no collection searched here holds the field `year` the fields name; they hold: none";
    assert_eq!((listed.hits.len(), listed.partial.as_deref()), (2, Some(told)));
    let alone = call_with(&engine, &filtered("year = 2020", &["notes"]), &Granted::Everything);
    let refused = "no searched collection holds the field `year` the filter names; they hold: none";
    assert_eq!(alone, Err(Fault::Misasked(refused.to_owned())));
    Ok(())
}

#[test]
fn notes_that_join_an_answer_late_are_paid_from_its_size() -> Tested {
    let far =
        answering(Answer { hits: vec![hit("shared/x.md:1-2", &"wireguard ".repeat(100), &[])], ..Answer::default() });
    let (rig, engine) = teamed(Arc::clone(&far))?;
    until(|| engine.close() == Ok(LeftUndone::Nothing));
    drop(engine);
    rig.add("empty", &rig.folder("empty", &[])?)?;
    let fresh = rig.engine_with(far)?;
    let found = answer_to(&fresh, &searching(&["wireguard"], &[], 600), &Granted::Everything)?;
    assert_eq!(found.partial.as_deref(), Some("empty holds nothing yet: sync fills it"));
    assert!(found.cost() <= 600, "{}", found.cost());
    assert_eq!(found.hits.first().map(|hit| hit.text.is_empty()), Some(false));
    Ok(())
}

#[test]
fn a_token_is_told_that_a_read_ran_out_of_time_in_the_sentence_every_caller_gets() -> Tested {
    let late = "the time ran out before it was read: ask again, or for less at once";
    let missed = Missed { pointer: "shared/a.md".to_owned(), reason: late.to_owned() };
    let far = reading_reply(Documents { failed: vec![missed], ..Documents::default() });
    let (rig, engine) = teamed(far)?;
    let reach = granted(&rig, "wide", &["team"], Rights { sync: false })?;
    let reasons = |asked: &Engine, pointers: &[&str]| {
        let Reply::Documents(read) = call_with(asked, &reading(pointers, 1_000), &reach)? else {
            return Err::<Vec<String>, Box<dyn std::error::Error>>("no read".into());
        };
        Ok(read.failed.into_iter().map(|one| one.reason).collect())
    };
    assert_eq!(reasons(&engine, &["team/a.md"])?, [late]);
    let clock = Arc::clone(&rig.clock);
    let slow = Scripted::new(move |_, _| {
        clock.advance(Duration::from_secs(40));
        Err(Fault::Unreachable(PLACED.to_owned()))
    });
    until(|| engine.close() == Ok(LeftUndone::Nothing));
    drop(engine);
    let hurried = rig.engine_with(slow)?;
    assert_eq!(reasons(&hurried, &["team/a.md", "team/b.md"])?, [UNTOLD, late]);
    Ok(())
}

#[test]
fn a_mistake_in_a_question_for_another_engine_alone_is_told_here_and_never_sent() -> Tested {
    let far = answering(Answer::default());
    let (rig, engine) = teamed(Arc::clone(&far))?;
    let reach = granted(&rig, "wide", &["team"], Rights { sync: false })?;
    let wrong = [
        filtered("year = ", &["team"]),
        searching(&[], &["team"], 4_000),
        searching(&["amber"], &["team"], usize::MAX),
    ];
    for asked in wrong {
        for caller in [&reach, &Granted::Everything] {
            let told = call_with(&engine, &asked, caller).err();
            assert!(matches!(told, Some(Fault::Misasked(_))), "{told:?}");
        }
    }
    assert_eq!(far.seen().iter().filter(|asked| matches!(asked.call, Call::Search(_))).count(), 0);
    Ok(())
}
