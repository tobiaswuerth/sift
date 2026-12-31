use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Deadline, millis, spanned};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::models::MODEL_LOADING;
use sift_model::engines::has_engine;
use sift_model::gpu::Gpu;
use sift_model::offered::ModelKind;
use sift_model::reading_folder::ReadingFolder;
use sift_model::stored::kind_word;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::engines::{EngineAsked, EngineMaker};
use crate::models::ModelRole;
use crate::setup::console::{Console, unwritten};
use crate::setup::directions::Routes;
use crate::setup::proving::Startable;
use crate::watching::watched;

const GPU_UNSEEN: &str = "whether an engine for the GPU is lacking could not be looked up";

pub(crate) struct Workshop<'a> {
    pub(crate) home: &'a Home,
    pub(crate) routes: &'a Routes<'a>,
    pub(crate) maker: &'a dyn EngineMaker,
}

struct EngineOwed {
    kind: &'static str,
    package: PathBuf,
}

fn packages(home: &Home, one: &Startable) -> Result<Vec<EngineOwed>, Fault> {
    let alone = |kind| vec![EngineOwed { kind, package: one.folder.clone() }];
    Ok(match one.role {
        ModelRole::Encoder => alone(kind_word(ModelKind::Embedding)),
        ModelRole::Ranker => alone(kind_word(ModelKind::Ranking)),
        ModelRole::Reader => {
            let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
            let model = ReadingFolder::lying(home.files.as_ref(), &one.folder, deadline)?;
            let parts = model.parts().into_iter();
            parts.map(|part| EngineOwed { kind: kind_word(part.kind), package: part.folder.to_owned() }).collect()
        }
    })
}

impl Workshop<'_> {
    fn owed(&self, gpu: &Gpu, one: &Startable) -> Result<Vec<EngineOwed>, Fault> {
        let mut owed = Vec::new();
        for engine in packages(self.home, one)? {
            if !has_engine(self.home.files.as_ref(), &engine.package, &gpu.name)? {
                owed.push(engine);
            }
        }
        Ok(owed)
    }

    fn build(&self, console: &mut Console<'_>, engine: &EngineOwed, builder: &Path) -> Result<(), Fault> {
        let asked = EngineAsked { package: &engine.package, builder };
        let ended = watched(console.look(), self.home.clock.as_ref(), None, || self.maker.build(&asked));
        ended.map_err(unwritten)?.map_err(|why| {
            let named = format!("the {} package {}", engine.kind, engine.package.display());
            Fault::Failed(format!("the engine of {named} was not built: {why}"))
        })
    }

    fn made(&self, console: &mut Console<'_>, gpu: &Gpu, one: &Startable) -> Result<SetupState, Fault> {
        let owed = self.owed(gpu, one)?;
        let Some(builder) = (!owed.is_empty()).then(|| self.maker.builder()).transpose()? else {
            return Ok(SetupState::Kept);
        };
        for engine in &owed {
            let EngineOwed { kind, .. } = engine;
            console.note(&format!("Building the engine of the {kind} package of {} for {}", one.package, gpu.name))?;
            let began = self.home.clock.now();
            self.build(console, engine, &builder)?;
            let took = self.home.clock.now().since(began);
            console.note(&format!("built in {}", spanned(Duration::from_secs(took.as_secs().max(1)))))?;
        }
        Ok(SetupState::Done)
    }

    fn furnished(&self, console: &mut Console<'_>, one: &Startable) -> Result<bool, Fault> {
        let began = self.home.clock.now();
        let (state, why) = match self.routes.gpu.as_ref().map(|gpu| self.made(console, gpu, one)) {
            None => (SetupState::Kept, Some(format!("{GPU_UNSEEN}: {}", self.routes.hindrance()))),
            Some(Ok(state)) => (state, None),
            Some(Err(fault)) => (SetupState::Failed, Some(fault.to_string())),
        };
        let took = millis(self.home.clock.now().since(began));
        let elapsed_ms = (state == SetupState::Done).then_some(took);
        console.tell(&SetupStep::Engines { package: &one.package, state, elapsed_ms, why: why.as_deref() })?;
        Ok(state != SetupState::Failed)
    }

    pub(crate) fn unbuilt(&self, console: &mut Console<'_>, startable: &[Startable]) -> Result<Vec<String>, Fault> {
        let mut unbuilt = Vec::new();
        for one in startable {
            if !self.furnished(console, one)? {
                unbuilt.push(one.package.clone());
            }
        }
        Ok(unbuilt)
    }
}
