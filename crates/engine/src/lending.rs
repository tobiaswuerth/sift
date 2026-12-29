use std::path::PathBuf;
use std::sync::Arc;

use sift_encode::Encoder;
use sift_sync::lent::{CalledBack, Lent, ReadingRecall};
use sift_sync::report::RecallCause;

use crate::config::{AgentNamed, Config, ModelChoice};
use crate::reply::{STOPPED_READING, STOPPED_SYNC};

pub(crate) const ENCODING: RecallsSaid = RecallsSaid {
    model_taken_out: "no model is set any more: this sync encodes no further",
    model_replaced: "another model was set: sync again to encode with it",
    agent_taken_out: "the settings name no other agent any more: sync again to encode on this machine",
    agent_replaced: "the settings name another agent or reach it in another way: sync again to encode with it",
    other_model_changed: "another of the models in the settings was changed: sync again to encode what is left",
    yielded: "another sync was asked for: it encodes what is left",
    stopped: STOPPED_SYNC,
};
pub(crate) const READING: RecallsSaid = RecallsSaid {
    model_taken_out: "the reading model was taken out of the settings: sync again, and what is held enters without it",
    model_replaced: "another reading model was set: sync again to read with it",
    agent_taken_out: "the settings name no other agent any more: sync again to read on this machine",
    agent_replaced: "the settings name another agent or reach it in another way: sync again to read with it",
    other_model_changed: "another of the models in the settings was changed: sync again to read what is left",
    yielded: "another sync was asked for: it goes on with the pages",
    stopped: STOPPED_READING,
};

pub(crate) struct RecallsSaid {
    model_taken_out: &'static str,
    model_replaced: &'static str,
    agent_taken_out: &'static str,
    agent_replaced: &'static str,
    other_model_changed: &'static str,
    pub(crate) yielded: &'static str,
    stopped: &'static str,
}

impl RecallsSaid {
    pub(crate) fn said(&self, cause: &RecallCause) -> String {
        let said = match cause {
            RecallCause::ModelTakenOut => self.model_taken_out,
            RecallCause::ModelReplaced => self.model_replaced,
            RecallCause::AgentTakenOut => self.agent_taken_out,
            RecallCause::AgentReplaced => self.agent_replaced,
            RecallCause::OtherModelChanged => self.other_model_changed,
            RecallCause::Unlent(why) => why,
            RecallCause::Yielded => self.yielded,
            RecallCause::Stopped => self.stopped,
        };
        said.to_owned()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct LentFrom {
    model: ModelChoice,
    agent: Option<AgentNamed>,
    certificate: Option<PathBuf>,
}

impl LentFrom {
    pub(crate) fn of(config: &Config, model: &ModelChoice) -> Self {
        Self { model: model.clone(), agent: config.agent.clone(), certificate: config.agent_certificate.clone() }
    }

    fn changed(&self, now: &Self) -> RecallCause {
        if self.model != now.model {
            RecallCause::ModelReplaced
        } else if self.agent.is_some() && now.agent.is_none() {
            RecallCause::AgentTakenOut
        } else if self == now {
            RecallCause::OtherModelChanged
        } else {
            RecallCause::AgentReplaced
        }
    }
}

pub(crate) struct LentModel<M: ?Sized> {
    pub(crate) model: Arc<M>,
    pub(crate) from: LentFrom,
}

pub(crate) enum Unlent {
    Unset,
    Unfit(String),
}

impl Unlent {
    pub(crate) fn cause(self) -> RecallCause {
        match self {
            Self::Unset => RecallCause::ModelTakenOut,
            Self::Unfit(why) => RecallCause::Unlent(why),
        }
    }
}

pub(crate) type Lender<M> = Arc<dyn Fn() -> Result<LentModel<M>, Unlent> + Send + Sync>;

pub(crate) type WantedBack = Box<dyn Fn() -> Option<RecallCause> + Send + Sync>;

pub(crate) struct LentOut<M: ?Sized> {
    pub(crate) model: Arc<M>,
    pub(crate) recall: Arc<ReadingRecall>,
}

pub(crate) fn lent_out<M>(lender: Lender<M>, wanted_back: WantedBack) -> Result<LentOut<M>, Unlent>
where
    M: ?Sized + Send + Sync + 'static,
{
    let LentModel { model, from } = lender()?;
    let held = Arc::clone(&model);
    let recall = move || match lender() {
        Err(unlent) => Some(unlent.cause()),
        Ok(now) if !Arc::ptr_eq(&now.model, &held) => Some(from.changed(&now.from)),
        Ok(_) => wanted_back(),
    };
    Ok(LentOut { model, recall: Arc::new(recall) })
}

pub(crate) fn encoder_lent(lender: Lender<dyn Encoder>, wanted_back: WantedBack) -> Result<Lent<dyn Encoder>, Unlent> {
    let LentOut { model, recall } = lent_out(lender, wanted_back)?;
    Ok(Lent {
        model,
        recall: Arc::new(move || recall().map(|cause| CalledBack { said: ENCODING.said(&cause), cause })),
    })
}
