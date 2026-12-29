use std::net::TcpListener;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_testkit::encoder::Fake;
use sift_testkit::scripted::WorkerScript;
use sift_testkit::vouched::hang_up_on;
use sift_testkit::worker::Serving;

use crate::ranking::{joined, ranker_folder, ranking_agent};
use crate::rig::{PATIENCE, Rig, Tested, served_by, status};

fn loaded(engine: &Engine, patience: Duration) -> Result<Models, Box<dyn std::error::Error>> {
    let reply = engine.call(&Call::Load(patience))?;
    let Reply::Loaded(models) = reply else { return Err(format!("no models: {reply:?}").into()) };
    Ok(models)
}

fn asked_for(address: &str) -> ModelStatus {
    let device = format!("the processor at {address}");
    ModelStatus::Ready { device, note: Some("a search asks for it".to_owned()) }
}

#[test]
fn a_load_starts_each_model_that_is_set_and_says_what_it_runs_on() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    assert_eq!(loaded(&engine, PATIENCE)?, Models::default());
    rig.model()?;
    let served = ranking_agent("r")?;
    served_by(&rig, &served)?;
    assert_eq!(loaded(&engine, PATIENCE)?, Models { model: asked_for(&served.address), ranker: ModelStatus::Unset });
    let (folder, _name) = ranker_folder(&rig)?;
    joined(&rig, &folder, &served)?;
    assert_eq!(
        loaded(&engine, PATIENCE)?,
        Models { model: asked_for(&served.address), ranker: asked_for(&served.address) }
    );
    Ok(())
}

#[test]
fn an_agent_that_could_not_be_reached_is_shown_with_why_and_tried_again_once_ten_seconds_are_over() -> Tested {
    let rig = Rig::new()?;
    rig.model()?;
    let gone = TcpListener::bind("127.0.0.1:0")?;
    let address = gone.local_addr()?;
    hang_up_on(gone, 1);
    rig.serve(&format!("tok@{address}"))?;
    let engine = rig.engine()?;
    let far = || -> Result<Option<String>, Box<dyn std::error::Error>> {
        Ok(status(&engine)?.agents.pop().ok_or("the agent the settings name")?.fault)
    };
    loaded(&engine, PATIENCE)?;
    let why = far()?.ok_or("a fault of that agent")?;
    assert_eq!(why, "it closed the connection during the TLS greeting");
    let _served = Serving::on(TcpListener::bind(address)?, "tok", WorkerScript::new(Fake::new("m")))?;
    assert_eq!(far()?, Some(why));
    rig.clock.advance(Duration::from_secs(11));
    assert_eq!(loaded(&engine, PATIENCE)?.model, asked_for(&address.to_string()));
    assert_eq!(far()?, None);
    Ok(())
}

#[test]
fn a_load_under_a_configuration_that_cannot_be_read_is_told_so() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    rig.home.put(CONFIG, b"{ broken")?;
    let fault = engine.call(&Call::Load(Duration::ZERO)).err().ok_or("a fault")?;
    assert!(matches!(&fault, Fault::Failed(said) if said.contains("is not a sift configuration")), "{fault}");
    Ok(())
}
