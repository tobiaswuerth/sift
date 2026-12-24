use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use sift_encode::worker::Program;
use sift_engine::call::Call;
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_testkit::encoder::Fake;
use sift_testkit::vouched::hang_up_on;
use sift_testkit::worker::Serving;

use crate::ranking::{joined, ranker_folder};
use crate::rig::{PATIENCE, Rig, Tested, Unplugged, modelled, modelled_ranker, options, worker_program};

fn loaded(engine: &Engine, patience: Duration) -> Result<Models, Box<dyn std::error::Error>> {
    let reply = engine.call(&Call::Load(patience))?;
    let Reply::Loaded(models) = reply else { return Err(format!("no models: {reply:?}").into()) };
    Ok(models)
}

fn ready() -> ModelStatus {
    ModelStatus::Ready { device: "cpu".to_owned(), note: None }
}

#[test]
fn a_load_starts_each_model_that_is_set_and_says_what_it_runs_on() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    assert_eq!(loaded(&engine, PATIENCE)?, Models::default());
    let served = Serving::start(rig.model()?, "tok", "m")?;
    rig.serve(&format!("tok@{}", served.address))?;
    assert_eq!(loaded(&engine, PATIENCE)?, Models { model: ready(), ranker: ModelStatus::Unset });
    let (folder, front) = ranker_folder(&rig)?;
    let ranking = Serving::ranking(front, "tok", "r")?;
    joined(&rig, &folder, &ranking)?;
    assert_eq!(loaded(&engine, PATIENCE)?, Models { model: ready(), ranker: ready() });
    Ok(())
}

#[test]
fn a_load_says_why_a_model_did_not_start_and_the_next_one_tries_it_at_once() -> Tested {
    let rig = Rig::new()?;
    let front = rig.model()?;
    let gone = TcpListener::bind("127.0.0.1:0")?;
    let address = gone.local_addr()?;
    hang_up_on(gone, 1);
    rig.serve(&format!("tok@{address}"))?;
    let engine = rig.engine()?;
    let ModelStatus::Failed(why) = loaded(&engine, PATIENCE)?.model else { return Err("a failure".into()) };
    assert!(why.starts_with("the model did not start: ") && why.contains(&address.to_string()), "{why}");
    let _served = Serving::on(TcpListener::bind(address)?, front, "tok", Fake::new("m"))?;
    assert_eq!(loaded(&engine, PATIENCE)?.model, ready());
    Ok(())
}

#[test]
fn a_load_tells_the_reason_that_the_worker_itself_gives() -> Tested {
    let rig = Rig::new()?;
    rig.model()?;
    let bare = rig.dir.path().join("no-runtime");
    std::fs::create_dir(&bare)?;
    rig.configure(|config| config.runtime = Some(bare.clone()))?;
    let program = Program { runtime: Some(bare.clone()), ..worker_program()? };
    let engine = Engine::open(rig.home, Options { program, ..options() }, Arc::new(Unplugged))?;
    let ModelStatus::Failed(why) = loaded(&engine, PATIENCE)?.model else { return Err("a failure".into()) };
    let named = format!("the model did not start: the runtime library {}", bare.display());
    assert!(why.starts_with(&named) && why.contains("cannot be loaded"), "{why}");
    Ok(())
}

#[test]
fn a_load_that_outlasts_its_patience_says_that_the_model_is_still_loading() -> Tested {
    let rig = Rig::new()?;
    let silent = TcpListener::bind("127.0.0.1:0")?;
    rig.serve(&format!("tok@{}", silent.local_addr()?))?;
    let engine = rig.engine()?;
    assert_eq!(loaded(&engine, Duration::from_millis(1))?.model, ModelStatus::Loading);
    drop(silent);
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

#[test]
fn a_load_starts_both_models_at_once_and_the_engine_is_not_idle_until_it_ends() -> Tested {
    let rig = Rig::new()?;
    let silent = TcpListener::bind("127.0.0.1:0")?;
    rig.serve(&format!("tok@{}", silent.local_addr()?))?;
    let (folder, front) = ranker_folder(&rig)?;
    let ranking = Serving::ranking(front, "tok", "r")?;
    joined(&rig, &folder, &ranking)?;
    let engine = Arc::new(rig.engine()?);
    let calling = Arc::clone(&engine);
    let waiting = std::thread::spawn(move || calling.call(&Call::Load(PATIENCE)));
    modelled_ranker(&engine, |seen| *seen == ready());
    modelled(&engine, |seen| *seen == ModelStatus::Loading);
    rig.clock.advance(Duration::from_secs(90));
    assert_eq!(engine.idle(), Duration::ZERO);
    rig.clock.advance(Duration::from_secs(90));
    drop(silent);
    let reply = waiting.join().map_err(|_panicked| "the call panicked")??;
    assert!(
        matches!(&reply, Reply::Loaded(Models { model: ModelStatus::Failed(_), ranker: ModelStatus::Ready { .. } })),
        "{reply:?}"
    );
    assert_eq!(engine.idle(), Duration::ZERO);
    rig.clock.advance(Duration::from_secs(90));
    assert_eq!(engine.idle(), Duration::from_secs(90));
    Ok(())
}
