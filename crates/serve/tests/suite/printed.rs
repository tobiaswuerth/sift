use std::time::Duration;

use serde_json::{Value, json};
use sift_engine::call::Call;
use sift_engine::reply::{ModelStatus, Models, Reply, Status};
use sift_engine::settings::table::InForce;
use sift_search::answer::{Answer, Hit, STEPS, Timed};
use sift_serve::wire::printed::{settings, shown};
use sift_serve::wire::setup::{SetupState, SetupStep, led};

use crate::far::{searching, through};
use crate::replies::{assert_round, hit, status};
use crate::rig::Tested;

#[test]
fn a_line_of_the_setup_is_json_and_its_advice_names_the_home_whatever_letters_that_holds() -> Tested {
    let missing = ["tiny".to_owned()];
    for invoked in ["sift", r#"sift --home "kept here\größe""#, "sift --home 'größe'"] {
        let why = "run `sift sync`, or `sift --home D sync` for another";
        let step = SetupStep::Model { package: None, state: SetupState::Failed, why: Some(why) };
        let told: Value = serde_json::from_str(&step.line(invoked))?;
        let advised = format!("run `{invoked} sync`, or `sift --home D sync` for another");
        assert_eq!(told, json!({ "step": "model", "package": null, "state": "failed", "why": advised }));
        let last = SetupStep::Ready { ready: false, missing: &missing, next: Some("sift setup") }.line(invoked);
        let ended: Value = serde_json::from_str(&last)?;
        assert_eq!(ended, json!({ "step": "ready", "ready": false, "missing": ["tiny"], "next": "sift setup" }));
    }
    Ok(())
}

#[test]
fn a_text_without_advice_stays_as_it_is_and_every_advice_in_one_is_led() {
    assert_eq!(led("sift keeps its data here", "sift --home D"), "sift keeps its data here");
    assert_eq!(led("`sift add`, then `sift sync`", "sift --home D"), "`sift --home D add`, then `sift --home D sync`");
    assert_eq!(led("`sift --home E sync`", "sift --home D"), "`sift --home E sync`");
}

#[test]
fn a_call_of_the_agent_is_written_as_it_stands_and_a_call_beside_it_gets_the_home() {
    let told = "start `sift agent --listen HOST:7000`, then `sift sync`";
    let led_told = "start `sift agent --listen HOST:7000`, then `sift --home D sync`";
    assert_eq!(led(told, "sift --home D"), led_told);
}

#[test]
fn the_settings_are_shown_with_their_file_and_what_each_is_about() -> Tested {
    let held =
        [InForce { key: "door.listen".to_owned(), value: "none".to_owned(), default: true, about: "the network door" }];
    let told: Value = serde_json::from_str(&settings("home/sift.toml", &held))?;
    let listed = json!([{ "key": "door.listen", "value": "none", "default": true, "about": "the network door" }]);
    assert_eq!(told, json!({ "file": "home/sift.toml", "settings": listed }));
    Ok(())
}

#[test]
fn the_times_of_a_searchs_steps_survive_the_trip() -> Tested {
    let steps = STEPS.iter().zip([0, 1_500, 3_000, 28_100, 100, 900]);
    let steps = steps.map(|(step, micros)| Timed { step, took: Duration::from_micros(micros) }).collect();
    assert_round(&searching(), &Reply::Answer(Answer { steps, ..Answer::default() }))
}

#[test]
fn a_step_no_sift_knows_or_with_a_time_that_is_none_is_left_out_and_one_too_long_is_cut_to_a_day() -> Tested {
    let body =
        r#"{"hits": [], "took_ms": {"parse": -1, "words": "long", "encode": 1e300, "vectors": 0, "napping": 5}}"#;
    let Reply::Answer(found) = through("/v1/search", 200, body, &searching())?? else { return Err("no answer".into()) };
    let day = Duration::from_hours(24);
    assert_eq!(found.steps, [("encode", day), ("vectors", Duration::ZERO)].map(|(step, took)| Timed { step, took }));
    let shown: Value = serde_json::from_str(&shown(&Reply::Answer(found)))?;
    assert_eq!(shown.pointer("/took_ms/vectors"), Some(&json!(0.0)));
    Ok(())
}

#[test]
fn what_each_model_runs_on_instead_and_that_a_hit_is_cut_survive_the_trip() -> Tested {
    let slowed = |kind: &str| ModelStatus::Ready {
        device: "the processor".to_owned(),
        note: Some(format!("an invented card could not load it: the {kind} library is damaged")),
    };
    let (ranker, reader) = (slowed("ranker"), slowed("reader"));
    assert_round(&Call::Status, &Reply::Status(Box::new(Status { ranker, reader, ..status() })))?;
    let loaded = Models { model: slowed("model"), ranker: slowed("ranker") };
    assert_round(&Call::Load(Duration::ZERO), &Reply::Loaded(loaded))?;
    let cut = Hit { cut: true, ..hit("docs/a.md:1-1", &[0]) };
    assert_round(&searching(), &Reply::Answer(Answer { hits: vec![cut], ..Answer::default() }))
}

#[test]
fn that_a_model_waits_and_why_survives_the_trip() -> Tested {
    let waiting = Models { model: ModelStatus::Waiting("an invented card is full".to_owned()), ..Models::default() };
    assert_round(&Call::Load(Duration::ZERO), &Reply::Loaded(waiting))
}

#[test]
fn a_model_that_waits_is_shown_as_waiting_with_what_it_waits_for() -> Tested {
    let model = ModelStatus::Waiting("the devices of this machine are not read yet".to_owned());
    let told: Value = serde_json::from_str(&shown(&Reply::Status(Box::new(Status { model, ..status() }))))?;
    assert_eq!(told.pointer("/model"), Some(&json!("waits: the devices of this machine are not read yet")));
    Ok(())
}
