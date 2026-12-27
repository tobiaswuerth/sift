use std::path::PathBuf;

use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_model::formula::Purpose;

use crate::arguments::Hardware;
use crate::models::{RemoteRun, run_elsewhere};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ModelRuns {
    encoder: Option<RemoteRun>,
    ranker: Option<RemoteRun>,
}

impl ModelRuns {
    pub(crate) fn with(self, kind: Purpose, run: RemoteRun) -> Result<Self, Fault> {
        let other = if kind == Purpose::Embedding { &self.ranker } else { &self.encoder };
        if other.as_ref().is_some_and(|other| other.worker.address == run.worker.address) {
            return Err(Fault::Refused(format!(
                "one sift-model runs one model, and `{}` is named for both: start one for each on the other machine, \
                 on a port of its own",
                run.worker.address
            )));
        }
        Ok(match kind {
            Purpose::Embedding => Self { encoder: Some(run), ..self },
            Purpose::Ranking => Self { ranker: Some(run), ..self },
        })
    }

    pub(crate) fn vouched_by(self, certificate: Option<&PathBuf>) -> Self {
        let vouched = |run: RemoteRun| RemoteRun { certificate: certificate.cloned(), ..run };
        Self { encoder: self.encoder.map(vouched), ranker: self.ranker.map(vouched) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Siting {
    AsSet(ModelRuns),
    Here(Hardware),
    Away(ModelRuns),
}

impl Siting {
    pub(crate) fn as_set(config: &Config) -> Self {
        let run = |kind| run_elsewhere(config, kind);
        Self::AsSet(ModelRuns { encoder: run(Purpose::Embedding), ranker: run(Purpose::Ranking) })
    }

    pub(crate) const fn hardware(&self) -> Option<Hardware> {
        match self {
            Self::Here(hardware) => Some(*hardware),
            Self::AsSet(_) | Self::Away(_) => None,
        }
    }

    pub(crate) const fn remote(&self, kind: Purpose) -> Option<&RemoteRun> {
        match (self, kind) {
            (Self::Here(_), _) => None,
            (Self::AsSet(runs) | Self::Away(runs), Purpose::Embedding) => runs.encoder.as_ref(),
            (Self::AsSet(runs) | Self::Away(runs), Purpose::Ranking) => runs.ranker.as_ref(),
        }
    }
}
