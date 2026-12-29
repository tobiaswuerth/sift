use std::sync::{Arc, Mutex};

use sift_core::held::{Asker, locked};
use sift_engine::call::Call;
use sift_engine::config::Remote;
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;

pub(crate) type Replied = Box<dyn Fn(&Remote, &Call) -> Result<Reply, Fault> + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) remote: Remote,
    pub(crate) call: Call,
    pub(crate) wait: CallWait,
}

pub(crate) struct Scripted {
    reply: Replied,
    seen: Mutex<Vec<Asked>>,
}

impl Scripted {
    pub(crate) fn new(reply: impl Fn(&Remote, &Call) -> Result<Reply, Fault> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { reply: Box::new(reply), seen: Mutex::default() })
    }

    pub(crate) fn seen(&self) -> Vec<Asked> {
        locked(&self.seen).clone()
    }
}

impl Far for Scripted {
    fn call(&self, remote: &Remote, call: &Call, wait: CallWait, _: &Asker) -> Result<Reply, Fault> {
        locked(&self.seen).push(Asked { remote: remote.clone(), call: call.clone(), wait });
        (self.reply)(remote, call)
    }
}
