use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_engine::call::{AnswerTime, Call, Syncing};
use sift_engine::config::Config;
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::reply::{Reply, SettingChanged, SyncPhase, Synced};
use sift_testkit::clock::until;

use crate::loading::{Waiting, finished, waiting};
use crate::rig::{Rig, Tested, listed, owned, status};
use crate::yielding::NOTES;

const SET: Duration = Duration::from_secs(7);
const MOMENT: Duration = Duration::from_nanos(1);
const LOOKS_WHILE_IT_WAITS: usize = 100;
const A_WEEK: Duration = Duration::from_hours(24 * 7);

type Called = JoinHandle<Result<Reply, Fault>>;

fn called(engine: &Arc<Engine>, answer: Option<AnswerTime>) -> Called {
    let (asking, call) = (Arc::clone(engine), Call::Sync(Syncing { collections: owned(&[]), answer }));
    std::thread::spawn(move || asking.call(&call))
}

fn encoding(engine: &Engine) {
    until(|| listed(engine).is_ok_and(|all| all.iter().all(|one| one.syncing == Some(SyncPhase::Meaning))));
}

fn assert_waits_on(engine: &Engine, called: &Called) -> Tested {
    for _ in 0..LOOKS_WHILE_IT_WAITS {
        listed(engine)?;
        assert!(!called.is_finished(), "it answered too early");
    }
    Ok(())
}

fn told(called: Called) -> Result<Synced, Box<dyn std::error::Error>> {
    let reply = called.join().map_err(|_broke| "the caller broke off")??;
    let Reply::Synced(mut synced) = reply else { return Err(format!("a sync was answered with {reply:?}").into()) };
    Ok(synced.pop().ok_or("one collection")?)
}

fn outcome(told: &Synced) -> (SyncPhase, u64, u64, Option<&str>) {
    (told.phase, told.added, told.encoded, told.fault.as_deref())
}

#[test]
fn a_sync_without_a_time_of_its_own_answers_after_the_settings_time_with_what_is_done_and_goes_on() -> Tested {
    let Waiting { engine, served, rig, .. } = waiting()?;
    rig.configure(|config| config.tuning.door_answer = SET)?;
    let engine = Arc::new(engine);
    let asked = called(&engine, None);
    encoding(&engine);
    rig.clock.advance(SET.saturating_sub(MOMENT));
    assert_waits_on(&engine, &asked)?;
    rig.clock.advance(MOMENT);
    assert_eq!(outcome(&told(asked)?), (SyncPhase::Meaning, 3, 0, None));
    served.resume();
    assert_eq!(outcome(&finished(&engine)?), (SyncPhase::Done, 3, 3, None));
    Ok(())
}

#[test]
fn a_sync_asked_for_its_answer_once_all_is_done_waits_however_long_it_takes() -> Tested {
    let Waiting { engine, served, rig, .. } = waiting()?;
    let engine = Arc::new(engine);
    let asked = called(&engine, Some(AnswerTime::OnceDone));
    encoding(&engine);
    rig.clock.advance(A_WEEK);
    assert_waits_on(&engine, &asked)?;
    served.resume();
    assert_eq!(outcome(&told(asked)?), (SyncPhase::Done, 3, 3, None));
    Ok(())
}

#[test]
fn a_status_names_the_settings_file_and_what_differs_from_the_defaults_and_nothing_else() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    let plain = status(&engine)?.settings;
    assert_eq!((plain.file, plain.changed), (rig.home.folder.join("sift.toml").to_string_lossy().into_owned(), vec![]));
    rig.configure(|config: &mut Config| config.tuning.door_answer = SET)?;
    let changed =
        [SettingChanged { key: "door.answer_seconds".to_owned(), value: "7".to_owned(), default: "50".to_owned() }];
    assert_eq!(status(&engine)?.settings.changed, changed);
    Ok(())
}

#[test]
fn a_sync_that_is_done_before_the_time_is_answered_without_that_time_passing() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let engine = Arc::new(rig.engine()?);
    let told = told(called(&engine, Some(AnswerTime::Within(SET))))?;
    assert_eq!(outcome(&told), (SyncPhase::Done, 3, 0, None));
    Ok(())
}

#[test]
fn of_two_calls_at_once_each_is_answered_by_its_own_time() -> Tested {
    let Waiting { engine, served, rig, .. } = waiting()?;
    rig.configure(|config| config.tuning.door_answer = SET)?;
    let engine = Arc::new(engine);
    let hurried = called(&engine, None);
    encoding(&engine);
    let patient = called(&engine, Some(AnswerTime::OnceDone));
    rig.clock.advance(SET);
    assert_ne!(told(hurried)?.phase, SyncPhase::Done);
    assert_waits_on(&engine, &patient)?;
    served.resume();
    assert_eq!(told(patient)?.phase, SyncPhase::Done);
    Ok(())
}

#[test]
fn a_doors_answer_time_is_a_whole_number_of_seconds_from_one_to_an_hour() -> Tested {
    let rig = Rig::new()?;
    let file = rig.home.folder.join("sift.toml");
    let read = |written: &str| {
        std::fs::write(&file, format!("[door]\nanswer_seconds = {written}\n"))?;
        Ok::<_, Box<dyn std::error::Error>>(rig.home.read())
    };
    rig.configure(|_config| {})?;
    for seconds in [1, 3_600] {
        assert_eq!(read(&seconds.to_string())??.tuning.door_answer, Duration::from_secs(seconds));
    }
    for refused in ["0", "3601", "-1", "\"5\"", "1.5"] {
        let said = read(refused)?.err().ok_or("a refusal")?.to_string();
        assert!(said.contains("`door.answer_seconds` "), "{refused}: {said}");
    }
    Ok(())
}
