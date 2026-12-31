use serde_json::{Value, json};
use sift_engine::config::{Config, ModelChoice};
use sift_engine::reply::{AgentStatus, ModelStatus, PROCESSOR_WORD};
use sift_testkit::reading_models::lay_stubs;

use crate::hanging::files;
use crate::named::OFFERED_NAME;
use crate::rig::{Tested, at};
use crate::scene::{Loading, Scene, at_step, last};
use crate::stationed::{ADDRESS, AGENT, PROGRAM, UNREACHED, at_agent, away, stationed};

const REFUSAL: &str = "the token of the agent is wrong";

fn silent_at(address: &str) -> AgentStatus {
    let fault = Some("nothing answers there".to_owned());
    AgentStatus {
        agent: address.to_owned(),
        fault,
        refused: false,
        put_off: false,
        devices: Vec::new(),
        unplaced: Vec::new(),
    }
}

fn refusing_at(address: &str) -> AgentStatus {
    AgentStatus { fault: Some(REFUSAL.to_owned()), refused: true, ..silent_at(address) }
}

fn full_at(address: &str) -> AgentStatus {
    AgentStatus { fault: Some(REFUSAL.to_owned()), put_off: true, ..silent_at(address) }
}

const HERE: Loading = |_patience| Ok(away(ModelStatus::Ready { device: PROCESSOR_WORD.to_owned(), note: None }));

fn assert_runs_on(scene: &Scene, device: &str) -> Tested {
    let seen = scene.run(&at_agent(AGENT), Some("\n"));
    let start = at_step(&seen.told, "start")?;
    let told = (at(&start, "/state"), at(&start, "/device"), at(&start, "/why"));
    assert_eq!(told, (json!("done"), json!(device), Value::Null), "{}", seen.told);
    let line = format!("\n  {OFFERED_NAME} runs on {device}\n");
    assert!(seen.said.contains(&line), "{}", seen.said);
    Ok(())
}

fn assert_start_step(scene: &Scene, missing: &Value, state: &str, why: Option<&str>) -> Tested {
    let seen = scene.run(&at_agent(AGENT), None);
    let start = at_step(&seen.told, "start")?;
    assert_eq!((at(&start, "/state"), at(&start, "/why")), (json!(state), json!(why)), "{}", seen.told);
    assert_eq!(at(&last(&seen.told)?, "/missing"), *missing);
    assert_eq!(seen.ready, Ok(*missing == json!([])));
    assert_eq!(scene.counter.home.read()?, stationed(scene)?);
    Ok(())
}

fn refused_why() -> String {
    format!("the agent at {ADDRESS} cannot be joined: {REFUSAL}")
}

fn awaited_why() -> String {
    format!(
        "the agent at {ADDRESS} does not answer yet: start there {PROGRAM} once `sift setup` has run there (nothing answers there)"
    )
}

#[test]
fn an_agent_that_is_down_is_awaited_also_where_this_machine_runs_the_model_meanwhile() -> Tested {
    let scene = Scene { agents: || vec![silent_at(ADDRESS)], loading: HERE, ..Scene::begin()? };
    assert_start_step(&scene, &json!([]), "awaited", Some(&awaited_why()))
}

#[test]
fn a_model_that_waits_for_room_ends_the_setup_well_and_says_what_it_waits_for() -> Tested {
    let scene = Scene {
        loading: |_patience| Ok(away(ModelStatus::Waiting("GPU 0 could not load it: out of memory".to_owned()))),
        ..Scene::begin()?
    };
    let why = "it waits for memory and is loaded once enough is free (GPU 0 could not load it: out of memory)";
    assert_start_step(&scene, &json!([]), "awaited", Some(why))
}

#[test]
fn an_agent_that_answers_is_not_awaited_because_another_one_is_down() -> Tested {
    let scene = Scene { agents: || vec![silent_at("other.example.org:7000")], loading: HERE, ..Scene::begin()? };
    assert_start_step(&scene, &json!([]), "done", None)
}

#[test]
fn a_model_the_far_agent_runs_is_said_to_run_at_its_address_and_nothing_follows() -> Tested {
    assert_runs_on(&Scene::begin()?, &format!("{PROCESSOR_WORD} at {ADDRESS}"))
}

#[test]
fn a_model_this_machine_runs_while_an_agent_is_set_says_nothing_of_the_agent() -> Tested {
    assert_runs_on(&Scene { loading: HERE, ..Scene::begin()? }, PROCESSOR_WORD)
}

#[test]
fn an_agent_that_refuses_this_engine_fails_the_start_also_where_this_machine_runs_the_model() -> Tested {
    let scene = Scene { agents: || vec![refusing_at(ADDRESS)], loading: HERE, ..Scene::begin()? };
    assert_start_step(&scene, &json!([OFFERED_NAME]), "failed", Some(&refused_why()))
}

#[test]
fn an_agent_that_refuses_this_engine_fails_the_start_where_no_model_runs_at_all() -> Tested {
    let scene = Scene {
        agents: || vec![refusing_at(ADDRESS)],
        loading: |_| Ok(away(ModelStatus::Unanswered(UNREACHED.to_owned()))),
        ..Scene::begin()?
    };
    assert_start_step(&scene, &json!([OFFERED_NAME]), "failed", Some(&refused_why()))
}

#[test]
fn an_agent_that_refuses_this_engine_fails_the_start_of_a_reading_model_that_waits_for_its_first_page() -> Tested {
    let reader = || ModelStatus::Unloaded;
    let scene = Scene { agents: || vec![refusing_at(ADDRESS)], reader, ..Scene::begin()? };
    let folder = scene.place("own");
    lay_stubs(&files(), &folder, "one")?;
    let named = Config { model: ModelChoice::Without, reader: ModelChoice::Package(folder), ..Config::default() };
    scene.counter.home.write(&named)?;
    let seen = scene.run(&at_agent(AGENT), None);
    let start = at_step(&seen.told, "start")?;
    assert_eq!((at(&start, "/state"), at(&start, "/why")), (json!("failed"), json!(refused_why())), "{}", seen.told);
    assert_eq!(seen.ready, Ok(false));
    Ok(())
}

#[test]
fn an_agent_that_cannot_be_reached_is_awaited_where_no_model_runs_at_all() -> Tested {
    let scene = Scene {
        agents: || vec![silent_at(ADDRESS)],
        loading: |_| Ok(away(ModelStatus::Failed(UNREACHED.to_owned()))),
        ..Scene::begin()?
    };
    assert_start_step(&scene, &json!([]), "awaited", Some(&awaited_why()))
}

#[test]
fn an_agent_that_puts_this_engine_off_fails_the_start_with_its_own_words_and_is_not_told_as_down() -> Tested {
    let nowhere: Loading = |_| Ok(away(ModelStatus::Unanswered(UNREACHED.to_owned())));
    for loading in [HERE, nowhere] {
        let scene = Scene { agents: || vec![full_at(ADDRESS)], loading, ..Scene::begin()? };
        assert_start_step(&scene, &json!([OFFERED_NAME]), "failed", Some(&refused_why()))?;
    }
    Ok(())
}
