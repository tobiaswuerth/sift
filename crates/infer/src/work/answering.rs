use std::io;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_proto::calls::{AnswerWork, CallHead, ModelAnswer};
use sift_proto::worker::WorkerNews;

use crate::work::held::WorkFault;
use crate::work::news_out::NewsOut;
use crate::work::signs::WorkSigns;

#[derive(Clone)]
pub(crate) struct CallDesk {
    pub(crate) out: Arc<NewsOut>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) signs: Arc<WorkSigns>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CallOver {
    Told,
    Broke(String),
}

pub(crate) fn micros(span: Duration) -> u64 {
    u64::try_from(span.as_micros()).unwrap_or(u64::MAX)
}

impl CallDesk {
    pub(crate) fn answer(
        &self,
        head: CallHead,
        aside: impl FnOnce() -> io::Result<Duration>,
        work: impl FnOnce() -> Result<AnswerWork, WorkFault>,
    ) -> io::Result<CallOver> {
        let CallHead { id, .. } = head;
        self.signs.advance(id, 0);
        let began = self.clock.now();
        let answered = work();
        let took = micros(self.clock.now().since(began).saturating_sub(aside()?));
        self.signs.end(id);
        let refused = |reason: String| WorkerNews::Refused { call: id, reason };
        let told = match answered {
            Ok(done) => WorkerNews::Answer(ModelAnswer { id, micros: took, work: done }),
            Err(WorkFault::Odd(reason)) => refused(reason),
            Err(WorkFault::Broke(mistaken)) if mistaken.harmless() => refused(mistaken.to_string()),
            Err(fault) => return Ok(CallOver::Broke(fault.to_string())),
        };
        self.out.tell(&told).map(|()| CallOver::Told)
    }
}
