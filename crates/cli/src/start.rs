use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_serve::client::EngineStart;

const BACKGROUND_IDLE: Duration = Duration::from_mins(5);

pub type Launcher = Arc<dyn Fn(&Path, &[OsString]) -> Result<(), Fault> + Send + Sync>;

struct Variable {
    name: &'static str,
    example: &'static str,
}

const IDLE: Variable = Variable { name: "SIFT4_IDLE_S", example: "whole seconds, as 3600" };
const ANSWER_DEADLINE: Variable = Variable { name: "SIFT4_DEADLINE_MS", example: "whole milliseconds, as 100" };

fn configured(variable: &Variable) -> Result<Option<u64>, Box<dyn Error>> {
    let Some(set) = std::env::var_os(variable.name).filter(|value| !value.is_empty()) else { return Ok(None) };
    let text = set.to_string_lossy();
    let (name, example) = (variable.name, variable.example);
    let count = text.parse().map_err(|error| format!("{name} is `{text}`: give {example} ({error})"))?;
    Ok(Some(count))
}

pub(crate) fn starter() -> Result<EngineStart, Box<dyn Error>> {
    let program = std::env::current_exe()?;
    Ok(engine_start(program, configured(&IDLE)?, configured(&ANSWER_DEADLINE)?, Arc::new(start)))
}

#[must_use]
pub fn engine_start(program: PathBuf, idle: Option<u64>, deadline: Option<u64>, launch: Launcher) -> EngineStart {
    let idle = idle.unwrap_or(BACKGROUND_IDLE.as_secs()).to_string();
    let deadline = deadline.map(|millis| ["--deadline".to_owned(), millis.to_string()]);
    Arc::new(move |home: &Home| {
        let arguments = ["--home".into(), home.folder.clone().into_os_string(), "serve".into(), "--idle".into()];
        let told = std::iter::once(OsString::from(&idle)).chain(deadline.iter().flatten().map(OsString::from));
        launch(&program, &arguments.into_iter().chain(told).collect::<Vec<_>>())
    })
}

fn unstarted(error: impl std::fmt::Display) -> Fault {
    Fault::Failed(format!("the engine could not be started: {error}"))
}

fn start(program: &Path, arguments: &[OsString]) -> Result<(), Fault> {
    sift_start::start(program, arguments, None).map_err(unstarted)
}
