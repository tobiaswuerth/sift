use sift_engine::config::Config;

use crate::arguments::Hardware;
use crate::models::{RemoteRun, run_elsewhere};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Siting {
    AsSet(Option<RemoteRun>),
    Here(Hardware),
    Away(RemoteRun),
}

impl Siting {
    pub(crate) fn as_set(config: &Config) -> Self {
        Self::AsSet(run_elsewhere(config))
    }

    pub(crate) const fn hardware(&self) -> Option<Hardware> {
        match self {
            Self::Here(hardware) => Some(*hardware),
            Self::AsSet(_) | Self::Away(_) => None,
        }
    }

    pub(crate) const fn remote(&self) -> Option<&RemoteRun> {
        match self {
            Self::Here(_) => None,
            Self::AsSet(run) => run.as_ref(),
            Self::Away(run) => Some(run),
        }
    }
}
