use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use sift_encode::worker::{RemoteWorker, Worker};
use sift_encode::{Encoder, Running, Urgency, WorkerFault, WorkerPatience};
use sift_testkit::clock::Still;
use sift_testkit::vouched::trusted;

use crate::scripted::{Shot, answer, shot};
use crate::{PATIENCE, RIG_DEADLINE, Remote, TOKEN, Talk, Tested, finished, greeting_then, opened, ready, said};

const ENDED: &str = "the model worker did not answer within 20 s: it is ended";
const SOON: Urgency = Urgency::Within(Duration::from_millis(1));
const LEAST: Duration = Duration::from_nanos(1);

struct Hearing {
    talk: Talk,
    heard: Sender<()>,
}

impl Hearing {
    fn shot(&mut self) -> Result<Shot, String> {
        let shot = shot(&mut self.talk)?;
        self.heard.send(()).map_err(|error| error.to_string())?;
        Ok(shot)
    }
}

struct Hushed {
    worker: Worker,
    clock: Arc<Still>,
    heard: Receiver<()>,
    server: Remote,
}

impl Hushed {
    fn begin(
        script: impl FnOnce(&mut Hearing) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (_folder, package) = opened(None)?;
        let (telling, heard) = channel();
        let (address, server) = greeting_then(ready(&package), move |talk| {
            let mut hearing = Hearing { talk, heard: telling };
            script(&mut hearing)?;
            hearing.talk.drain()
        })?;
        let clock = Arc::new(Still::default());
        let patience = WorkerPatience { clock: Arc::<Still>::clone(&clock), most: PATIENCE };
        let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &patience)?;
        Ok(Self { worker, clock, heard, server })
    }

    fn given_up(&self) -> Tested {
        let asked = self.worker.submit(vec![vec![7]], SOON)?;
        self.heard.recv_timeout(RIG_DEADLINE)?;
        assert_eq!(asked.finish(), Err(WorkerFault::Late(Duration::from_millis(1))));
        Ok(())
    }

    fn answered(&self) -> Tested {
        assert_eq!(self.worker.encode(vec![vec![8]], Urgency::Within(RIG_DEADLINE))?.len(), 1);
        self.heard.recv_timeout(RIG_DEADLINE)?;
        Ok(())
    }

    fn assert_ended(self) -> Tested {
        assert_eq!(said(self.worker.encode(vec![vec![9]], SOON)).as_deref(), Some(ENDED));
        assert_eq!(self.worker.broken().map(|fault| fault.to_string()).as_deref(), Some(ENDED));
        finished(self.server)?;
        Ok(())
    }
}

#[test]
fn a_worker_that_answers_no_search_within_its_patience_is_ended_by_the_next_search() -> Tested {
    let hushed = Hushed::begin(|hearing| {
        hearing.shot()?;
        hearing.shot().map(drop)
    })?;
    hushed.given_up()?;
    hushed.clock.advance(PATIENCE.saturating_sub(LEAST));
    hushed.given_up()?;
    assert_eq!(hushed.worker.broken(), None);
    hushed.clock.advance(LEAST);
    hushed.assert_ended()
}

#[test]
fn each_answer_begins_the_patience_with_the_calls_still_owed_anew() -> Tested {
    let hushed = Hushed::begin(|hearing| {
        let first = hearing.shot()?;
        hearing.shot()?;
        let third = hearing.shot()?;
        answer(&mut hearing.talk, &first)?;
        answer(&mut hearing.talk, &third)?;
        hearing.shot().map(drop)
    })?;
    hushed.given_up()?;
    hushed.given_up()?;
    hushed.clock.advance(PATIENCE.saturating_sub(LEAST));
    hushed.answered()?;
    hushed.clock.advance(PATIENCE.saturating_sub(LEAST));
    hushed.given_up()?;
    hushed.clock.advance(LEAST);
    hushed.assert_ended()
}

#[test]
fn a_worker_that_owes_no_answer_is_not_ended_however_long_nobody_asks() -> Tested {
    let hushed = Hushed::begin(|hearing| {
        for _ in 0..2 {
            let heard = hearing.shot()?;
            answer(&mut hearing.talk, &heard)?;
        }
        Ok(())
    })?;
    hushed.answered()?;
    hushed.clock.advance(PATIENCE * 100);
    hushed.answered()?;
    assert_eq!(hushed.worker.broken(), None);
    drop(hushed.worker);
    finished(hushed.server)?;
    Ok(())
}

#[test]
fn a_call_after_a_long_rest_has_the_whole_patience_before_it() -> Tested {
    let hushed = Hushed::begin(|hearing| {
        let heard = hearing.shot()?;
        answer(&mut hearing.talk, &heard)?;
        hearing.shot()?;
        hearing.shot().map(drop)
    })?;
    hushed.answered()?;
    hushed.clock.advance(PATIENCE * 100);
    hushed.given_up()?;
    hushed.clock.advance(PATIENCE.saturating_sub(LEAST));
    hushed.given_up()?;
    assert_eq!(hushed.worker.broken(), None);
    hushed.clock.advance(LEAST);
    hushed.assert_ended()
}

#[test]
fn a_batch_waited_for_alone_ends_a_worker_that_stays_silent_past_its_patience() -> Tested {
    let hushed = Hushed::begin(|hearing| hearing.shot().map(drop))?;
    let batch = hushed.worker.submit(vec![vec![7]], Urgency::Bulk)?;
    hushed.heard.recv_timeout(RIG_DEADLINE)?;
    hushed.clock.advance(PATIENCE.saturating_sub(LEAST));
    assert!(!batch.arrived(LEAST));
    assert_eq!(hushed.worker.broken(), None);
    hushed.clock.advance(LEAST);
    assert!(batch.arrived(LEAST));
    assert_eq!(batch.finish(), Err(WorkerFault::Ended(ENDED.to_owned())));
    assert_eq!(hushed.worker.broken().map(|fault| fault.to_string()).as_deref(), Some(ENDED));
    finished(hushed.server)?;
    Ok(())
}
