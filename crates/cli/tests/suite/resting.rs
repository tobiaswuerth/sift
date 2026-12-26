use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_cli::settle::ended;
use sift_encode::worker::Program;
use sift_engine::calendar::machine_calendar;
use sift_engine::call::Call;
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::launcher::start_reader;
use sift_engine::reply::{ModelStatus, Reply};
use sift_engine::starter::threaded;
use sift_sched::pool::Naps;
use sift_serve::far::HttpFar;
use sift_serve::host::Doors;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};

use crate::meaning::modelled;
use crate::rig::{Tested, quiet, sift, worker};

const LONG: Duration = Duration::from_secs(60);

fn model_of(engine: &Engine) -> Result<ModelStatus, Fault> {
    let Reply::Status(status) = engine.call(&Call::Status)? else { return Err(Fault::failed("no status")) };
    Ok(status.model)
}

#[test]
fn an_engine_that_serves_without_an_end_lets_go_of_a_model_that_nobody_asks() -> Tested {
    let (kit, model) = modelled()?;
    sift(&kit.home, &["model", &model])?;
    quiet(&kit.home)?;
    let clock = Arc::new(Still::default());
    let home = Home::new(&kit.home, Arc::new(Disk::from(Arc::<Still>::clone(&clock))), Arc::<Still>::clone(&clock));
    let far = Arc::new(HttpFar::new(&home));
    let options = Options {
        program: Program::new(worker()?),
        converter: PathBuf::from("no-converter"),
        deadline: LONG,
        threads: 2,
        starter: threaded(),
        launcher: Arc::new(start_reader),
        calendar: machine_calendar(),
        naps: Naps::default(),
    };
    let engine = Engine::open(home, options, far)?;
    engine.call(&Call::Load(LONG))?;
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping);
    assert!(ended(&engine, None, Doors::Open));
    assert!(matches!(model_of(&engine)?, ModelStatus::Ready { .. }));
    clock.advance(engine.config().tuning.model_idle);
    assert!(ended(&engine, None, Doors::Paused));
    assert!(matches!(model_of(&engine)?, ModelStatus::Ready { .. }));
    assert!(ended(&engine, None, Doors::Open));
    until(|| model_of(&engine).is_ok_and(|seen| seen == ModelStatus::Unloaded));
    engine.close()?;
    Ok(())
}
