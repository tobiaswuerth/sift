use std::sync::Arc;

use sift_core::time::Moment;
use sift_proto::asks::EngineAsk;

use crate::link::{AgentLink, MOST_USED, serves};

#[derive(Clone)]
pub(crate) struct SoughtAt {
    models: Vec<u32>,
    pub(crate) at: Moment,
}

impl SoughtAt {
    pub(crate) fn of(models: &[u32], at: Moment) -> Self {
        let mut sought = Self { models: models.to_vec(), at };
        sought.models.truncate(MOST_USED);
        sought
    }

    pub(crate) fn tell(&self, link: &AgentLink, joined: &[Arc<AgentLink>]) {
        let wanted = |model: &u32| serves(link, *model) || !joined.iter().any(|one| serves(one, *model));
        let models: Vec<u32> = self.models.iter().copied().filter(wanted).collect();
        if !models.is_empty() || self.models.is_empty() {
            link.say(&EngineAsk::Sought { models });
        }
    }
}
