use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::text::told;
use sift_core::time::{Clock, Moment};
use sift_encode::Encoder;
use sift_sched::pool::spawned;

pub(crate) type Start = Arc<dyn Fn() -> Result<Arc<dyn Encoder>, String> + Send + Sync>;

pub(crate) const NONE: &str = "no model is set for this home: set one with `sift model FOLDER`";

/// How long after a failed start the next call that needs the model tries again.
const RETRY: Duration = Duration::from_secs(30);

enum State {
    Idle,
    Loading,
    Ready(Arc<dyn Encoder>),
    Failed(String, Moment),
}

pub(crate) struct Models {
    state: Mutex<State>,
    changed: Condvar,
    start: Option<Start>,
    clock: Arc<dyn Clock>,
}

impl Models {
    pub(crate) fn new(start: Option<Start>, clock: Arc<dyn Clock>) -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(State::Idle), changed: Condvar::new(), start, clock })
    }

    pub(crate) const fn set(&self) -> bool {
        self.start.is_some()
    }

    pub(crate) fn encoder(self: &Arc<Self>, patience: Duration) -> Result<Arc<dyn Encoder>, String> {
        let start = Arc::clone(self.start.as_ref().ok_or(NONE)?);
        let mut state = locked(&self.state);
        if matches!(&*state, State::Ready(encoder) if encoder.broken().is_some()) {
            // A worker whose link broke is started anew; the broken one ends once no sync holds it.
            let broken = std::mem::replace(&mut *state, State::Idle);
            drop(state);
            drop(broken);
            state = locked(&self.state);
        }
        if matches!(&*state, State::Failed(_, at) if self.clock.now().since(*at) >= RETRY) {
            // A worker that could not be started, as one on a machine that was down, is tried again in a while.
            *state = State::Idle;
        }
        if matches!(*state, State::Idle) {
            let models = Arc::clone(self);
            spawned("sift-model-start", move || models.loaded(start.as_ref())).map_err(told)?;
            *state = State::Loading;
        }
        state = awaited(&self.changed, state, patience, |state| matches!(state, State::Loading));
        match &*state {
            State::Ready(encoder) => Ok(Arc::clone(encoder)),
            State::Failed(reason, _) => Err(reason.clone()),
            State::Idle | State::Loading => Err("the model is still loading".to_owned()),
        }
    }

    fn loaded(&self, start: &(dyn Fn() -> Result<Arc<dyn Encoder>, String> + Send + Sync)) {
        let started = start();
        let mut state = locked(&self.state);
        *state = match started {
            Ok(encoder) => State::Ready(encoder),
            Err(reason) => State::Failed(format!("the model did not start: {reason}"), self.clock.now()),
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
            State::Failed(reason, _) => reason.clone(),
        }
    }
}
