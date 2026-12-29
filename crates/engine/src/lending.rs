use std::path::PathBuf;
use std::sync::Arc;

use sift_sync::lent::Lent;

use crate::config::{AgentNamed, Config, ModelChoice};
use crate::fault::Fault;

pub(crate) const UNSET: &str = "no model is set any more: this sync encodes no further";
pub(crate) const REMOVED: &str = "its collection was removed: this sync encodes no further";
pub(crate) const YIELDED: &str = "another sync was asked for: it encodes what is left";
const REPLACED: &str = "another model was set: sync again to encode with it";
const TAKEN_OUT: &str = "the settings name no other agent any more: sync again to encode on this machine";
const MOVED: &str = "the settings name another agent or reach it in another way: sync again to encode with it";
const CHANGED_BESIDE: &str = "another of the models in the settings was changed: sync again to encode what is left";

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

    fn changed(&self, now: &Self) -> &'static str {
        if self.model != now.model {
            REPLACED
        } else if self.agent.is_some() && now.agent.is_none() {
            TAKEN_OUT
        } else if self == now {
            CHANGED_BESIDE
        } else {
            MOVED
        }
    }
}

pub(crate) struct LentModel<M: ?Sized> {
    pub(crate) model: Arc<M>,
    pub(crate) from: LentFrom,
}

pub(crate) enum Lending<M: ?Sized> {
    Model(LentModel<M>),
    Gone(String),
}

pub(crate) type Lender<M> = Arc<dyn Fn() -> Lending<M> + Send + Sync>;

pub(crate) trait Borrower: Send + Sync {
    fn overtaken(&self) -> Option<&'static str>;
}

pub(crate) fn lent<M: ?Sized + Send + Sync + 'static>(
    lender: Lender<M>,
    borrower: Box<dyn Borrower>,
) -> Result<Lent<M>, Fault> {
    let LentModel { model, from } = match lender() {
        Lending::Model(lent) => lent,
        Lending::Gone(why) => return Err(Fault::Refused(why)),
    };
    let held = Arc::clone(&model);
    let recall = move || match lender() {
        Lending::Gone(why) => Some(why),
        Lending::Model(now) if !Arc::ptr_eq(&now.model, &held) => Some(from.changed(&now.from).to_owned()),
        Lending::Model(_) => borrower.overtaken().map(str::to_owned),
    };
    Ok(Lent { model, recall: Arc::new(recall) })
}
