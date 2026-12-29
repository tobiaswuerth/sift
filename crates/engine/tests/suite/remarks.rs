use sift_core::held::Asker;
use sift_engine::access::Granted;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::reply::{Described, Documents, Missed, Reply, SyncPhase, Synced};
use sift_search::answer::Answer;

use crate::fakes::Scripted;
use crate::remote::{answering, hit, teamed};
use crate::rig::{Tested, answered, listed, places, read, searching, sync, syncing};

#[test]
fn a_remote_collection_that_may_not_be_synced_from_here_fails_only_a_sync_that_names_it() -> Tested {
    let refusal = "this token may search and read its collections but may not sync";
    let far = Scripted::new(move |_, _| Err(Fault::Misasked(refusal.to_owned())));
    let (_rig, engine) = teamed(far)?;
    let told = |names: &[&str]| -> Result<_, Box<dyn std::error::Error>> {
        let told = sync(&engine, names, Wait::Words)?;
        let team = told.into_iter().find(|one| one.name == "team").ok_or("a report on it")?;
        Ok((team.phase, team.fault, team.note))
    };
    let note = "the engine that serves this collection syncs it: the token it is reached with here may not";
    assert_eq!(told(&[])?, (SyncPhase::Done, None, Some(note.to_owned())));
    assert_eq!(told(&["team"])?, (SyncPhase::Done, Some(refusal.to_owned()), None));
    assert_eq!(shown_to_a_token(&engine)?, [(None, Some(note.to_owned()))]);
    Ok(())
}

type Shown = Vec<(Option<String>, Option<String>)>;

fn shown_to_a_token(engine: &Engine) -> Result<Shown, Box<dyn std::error::Error>> {
    let reach = Granted::Scoped { collections: ["team".to_owned()].into(), sync: true };
    let Reply::Synced(shown) = call_with(engine, &syncing(&[], Wait::Words), &reach, &Asker::default())? else {
        return Err("a sync is answered with its report".into());
    };
    Ok(shown.into_iter().map(|one| (one.fault, one.note)).collect())
}

#[test]
fn a_token_holder_is_shown_no_other_note_of_a_sync() -> Tested {
    let far = Scripted::new(|_, _| {
        let note = Some("set to rtx, runs on cpu: a library of this machine is missing".to_owned());
        Ok(Reply::Synced(vec![Synced { name: "shared".to_owned(), note, ..Synced::default() }]))
    });
    let (_rig, engine) = teamed(far)?;
    assert_eq!(shown_to_a_token(&engine)?, [(None, None)]);
    Ok(())
}

#[test]
fn a_remote_collection_that_is_gone_fails_every_sync_of_the_home() -> Tested {
    let gone = "there is no collection `shared`";
    let (_rig, engine) = teamed(Scripted::new(move |_, _| Err(Fault::Misasked(gone.to_owned()))))?;
    let told = sync(&engine, &[], Wait::Words)?.into_iter().map(|one| (one.name, one.fault)).collect::<Vec<_>>();
    assert_eq!(told, [("notes".to_owned(), None), ("team".to_owned(), Some(gone.to_owned()))]);
    Ok(())
}

#[test]
fn a_remote_that_answers_for_another_collection_is_left_out_and_not_shown_as_finding_nothing() -> Tested {
    let far = Scripted::new(|_, _| {
        let hits = vec![hit("shared/a.md:1-2", "amber", &[]), hit("other/a.md:1-2", "amber", &[])];
        Ok(Reply::Answer(Answer { hits, ..Answer::default() }))
    });
    let (_rig, engine) = teamed(far)?;
    let found = answered(&engine, &searching(&["tunnel"], &["team"], 4_000))?;
    let told = "team was left out: the remote engine answered another call than the one asked";
    assert_eq!((found.hits.len(), found.partial.as_deref()), (0, Some(told)));
    Ok(())
}

#[test]
fn what_a_remote_says_is_cut_so_that_it_pushes_no_hit_out_of_an_answer_and_fills_no_list() -> Tested {
    let long = "so it is ".repeat(4_000);
    let far = Scripted::new(move |_, call| match call {
        Call::Read(_) => {
            let failed = vec![Missed { pointer: "shared/a.md".to_owned(), reason: long.clone() }];
            Ok(Reply::Documents(Documents { failed, ..Documents::default() }))
        }
        Call::Collections => {
            let fault = Some(long.clone());
            Ok(Reply::Collections(vec![Described { name: "shared".to_owned(), fault, ..Described::default() }]))
        }
        Call::Sync(_) => {
            let said = Some(long.clone());
            let synced = Synced { name: "shared".to_owned(), fault: said.clone(), note: said, ..Synced::default() };
            Ok(Reply::Synced(vec![synced]))
        }
        Call::Search(_) | Call::Load(_) | Call::Status | Call::Stop => {
            let hits = vec![hit("shared/a.md:1-2", "amber", &[])];
            Ok(Reply::Answer(Answer { hits, partial: Some(long.clone()), ..Answer::default() }))
        }
    });
    let (_rig, engine) = teamed(far)?;
    let kept = format!("{}so it ...", "so it is ".repeat(55));
    let found = answered(&engine, &searching(&["tunnel"], &["team"], 4_000))?;
    let noted = format!("team: {} ...", "so it is ".repeat(55).trim_end());
    assert_eq!((places(&found), found.partial.clone()), (vec!["team/a.md:1-2"], Some(noted)));
    assert_eq!(told_beside(&engine)?, [kept.as_str(); 3]);
    let synced = sync(&engine, &["team"], Wait::Words)?.into_iter().map(|one| one.note).collect::<Vec<_>>();
    assert_eq!(synced, [Some(kept)]);
    Ok(())
}

fn told_beside(engine: &Engine) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let missed = read(engine, &["team/a.md"], 4_000)?.failed.into_iter().map(|one| one.reason);
    let shown = listed(engine)?.into_iter().filter(|one| one.name == "team").filter_map(|one| one.fault);
    let synced = sync(engine, &["team"], Wait::Words)?.into_iter().filter_map(|one| one.fault);
    Ok(missed.chain(shown).chain(synced).collect())
}

#[test]
fn the_reason_why_a_remote_failed_is_cut_as_well() -> Tested {
    let long = "so it is ".repeat(4_000);
    let (_rig, engine) = teamed(Scripted::new(move |_, _| Err(Fault::Failed(long.clone()))))?;
    let kept = format!("{}so it ...", "so it is ".repeat(55));
    let found = answered(&engine, &searching(&["tunnel"], &["team"], 4_000))?;
    assert_eq!(found.partial, Some(format!("team was left out: {kept}")));
    assert_eq!(told_beside(&engine)?, [kept.as_str(); 3]);
    Ok(())
}

#[test]
fn what_a_remote_says_is_shown_whole_up_to_500_bytes_and_cut_between_two_letters() -> Tested {
    for (said, shown) in [
        ("é".repeat(247), "é".repeat(247)),
        (format!("{}!", "é".repeat(247)), format!("{} ...", "é".repeat(247))),
        (format!("!{}", "é".repeat(247)), format!("!{} ...", "é".repeat(246))),
    ] {
        let (_rig, engine) = teamed(answering(Answer { partial: Some(said), ..Answer::default() }))?;
        let found = answered(&engine, &searching(&["tunnel"], &["team"], 4_000))?;
        assert_eq!(found.partial, Some(format!("team: {shown}")));
    }
    Ok(())
}
