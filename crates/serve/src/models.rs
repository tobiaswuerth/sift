use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::text::told;
use sift_encode::Encoder;
use sift_sched::pool::spawned;

pub(crate) type Start = Box<dyn Fn() -> Result<Arc<dyn Encoder>, String> + Send + Sync>;

pub(crate) const NONE: &str = "no model is set for this home: set one with `sift model FOLDER`";

enum State {
    Idle,
    Loading,
    Ready(Arc<dyn Encoder>),
    Failed(String),
}

pub(crate) struct Models {
    state: Mutex<State>,
    changed: Condvar,
    start: Option<Start>,
}

impl Models {
    pub(crate) fn new(start: Option<Start>) -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(State::Idle), changed: Condvar::new(), start })
    }

    pub(crate) const fn set(&self) -> bool {
        self.start.is_some()
    }

    pub(crate) fn encoder(self: &Arc<Self>, patience: Duration) -> Result<Arc<dyn Encoder>, String> {
        if self.start.is_none() {
            return Err(NONE.to_owned());
        }
        let mut state = locked(&self.state);
        if matches!(&*state, State::Ready(encoder) if encoder.broken().is_some()) {
            // A worker whose link broke is started anew; the broken one ends once no sync holds it.
            let broken = std::mem::replace(&mut *state, State::Idle);
            drop(state);
            drop(broken);
            state = locked(&self.state);
        }
        if matches!(*state, State::Idle) {
            let models = Arc::clone(self);
            spawned("sift-model-start", move || models.loaded()).map_err(told)?;
            *state = State::Loading;
        }
        state = awaited(&self.changed, state, patience, |state| matches!(state, State::Loading));
        match &*state {
            State::Ready(encoder) => Ok(Arc::clone(encoder)),
            State::Failed(reason) => Err(reason.clone()),
            State::Idle | State::Loading => Err("the model is still loading".to_owned()),
        }
    }

    fn loaded(&self) {
        let started = self.start.as_ref().map(|start| start());
        let mut state = locked(&self.state);
        *state = match started {
            Some(Ok(encoder)) => State::Ready(encoder),
            Some(Err(reason)) => State::Failed(format!("the model did not start: {reason}")),
            None => State::Failed(NONE.to_owned()),
        };
        drop(state);
        self.changed.notify_all();
    }

    pub(crate) fn described(&self) -> String {
        match &*locked(&self.state) {
            _ if self.start.is_none() => "none".to_owned(),
            State::Idle => "not started".to_owned(),
            State::Loading => "loading".to_owned(),
            State::Ready(encoder) => format!("ready on {}", encoder.model().device),
            State::Failed(reason) => reason.clone(),
        }
    }
}
