use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_engine::fault::Fault;
use sift_engine::home::{Home, standing};
use sift_serve::client::EngineStart;

pub type Launcher = Arc<dyn Fn(&Path, &[OsString]) -> Result<(), Fault> + Send + Sync>;

pub(crate) fn starter() -> Result<EngineStart, Box<dyn Error>> {
    Ok(engine_start(std::env::current_exe()?, Arc::new(start)))
}

#[must_use]
pub fn engine_start(program: PathBuf, launch: Launcher) -> EngineStart {
    Arc::new(move |home: &Home| {
        let idle = standing(home)?.config.tuning.engine_idle.as_secs();
        let arguments = ["--home".into(), home.folder.clone().into_os_string(), "serve".into(), "--idle".into()];
        let told = std::iter::once(OsString::from(idle.to_string()));
        launch(&program, &arguments.into_iter().chain(told).collect::<Vec<_>>())
    })
}

fn unstarted(error: impl std::fmt::Display) -> Fault {
    Fault::Failed(format!("the engine could not be started: {error}"))
}

fn start(program: &Path, arguments: &[OsString]) -> Result<(), Fault> {
    sift_start::start(program, arguments).map_err(unstarted)
}
