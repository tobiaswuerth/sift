use serde_json::json;
use sift_cli::arguments::SetupArguments;
use sift_cli::setup::Console;
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::reply::{AgentStatus, ModelStatus};
use sift_fetch::screen::Screen;
use sift_model::offered::ModelKind;
use sift_testkit::tiny::TinyModel;

use crate::named::OFFERED_NAME;
use crate::rig::Tested;
use crate::scene::{BRIEF, Scene, at_step};
use crate::stationed::{ADDRESS, AGENT, at_agent, away};

const OWN_SILENT: &str = "the model did not start: this machine's own agent does not answer";

#[test]
fn a_ranking_model_that_is_on_an_agent_is_offered_to_be_kept_under_its_name() -> Tested {
    let scene = Scene::offering(TinyModel::Ranker, ModelKind::Ranking)?;
    scene.run(&at_agent(AGENT), None);
    let again = scene.run(&SetupArguments::default(), Some("\n\n"));
    let kept = format!("  keep  as it is set: the ranking model on the agent at {ADDRESS}\n");
    assert!(again.said.contains(&kept), "{}", again.said);
    assert_eq!(again.ready, Ok(true));
    Ok(())
}

#[test]
fn an_engine_that_answers_a_status_with_something_else_fails_the_setup_and_says_what_it_answered() -> Tested {
    let scene = Scene::begin()?;
    let reply = away(ModelStatus::Unloaded);
    let (mut input, mut said, mut told) = (std::io::Cursor::new(""), Vec::new(), Vec::new());
    let console = Console {
        input: &mut input,
        said: &mut said,
        told: &mut told,
        attended: false,
        screen: Screen::Lines,
        invoked: "sift",
        watched_every: BRIEF,
    };
    let answering = reply.clone();
    let ready = scene.led(console, &at_agent(AGENT), &mut |_: &Call| Ok(answering.clone()));
    let wanted = format!("the engine answered a status with {reply:?}");
    assert_eq!(ready, Err(Fault::Failed(wanted)));
    Ok(())
}

fn answering(fault: Option<&str>) -> Vec<AgentStatus> {
    let fault = fault.map(str::to_owned);
    let agent = ADDRESS.to_owned();
    vec![AgentStatus { agent, fault, refused: false, put_off: false, devices: Vec::new(), unplaced: Vec::new() }]
}

#[test]
fn a_far_agent_that_answered_is_not_awaited_when_this_machines_own_agent_leaves_the_model_unanswered() -> Tested {
    let scene = Scene {
        loading: |_| Ok(away(ModelStatus::Unanswered(OWN_SILENT.to_owned()))),
        agents: || answering(None),
        ..Scene::begin()?
    };
    let seen = scene.run(&at_agent(AGENT), None);
    let start =
        json!({"step": "start", "package": OFFERED_NAME, "state": "failed", "elapsed_ms": 0, "why": OWN_SILENT});
    assert_eq!(at_step(&seen.told, "start")?, start);
    assert_eq!(seen.ready, Ok(false));
    Ok(())
}
