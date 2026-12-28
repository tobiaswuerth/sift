use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkOwed, WorkerFault};
use sift_sync::Plan;
use sift_sync::control::CONTROL;
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::Kit;

use crate::support::{plan, put, run, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);

struct Shaky {
    inner: Arc<Fake>,
    sent: AtomicUsize,
    refusals: Mutex<Vec<WorkerFault>>,
    controls: AtomicUsize,
}

impl Shaky {
    fn refusing(refusals: Vec<WorkerFault>) -> Arc<Self> {
        let inner = Arc::new(Fake::new("m"));
        Arc::new(Self { inner, sent: AtomicUsize::new(0), refusals: Mutex::new(refusals), controls: 0.into() })
    }
}

impl ModelSeam for Shaky {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        self.inner.standing()
    }

    fn owe(&self, owed: WorkOwed) {
        self.inner.owe(owed);
    }
}

impl Encoder for Shaky {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        if text == CONTROL {
            self.controls.fetch_add(1, Ordering::SeqCst);
            let refusal = locked(&self.refusals).pop();
            if let Some(fault) = refusal {
                return Err(fault);
            }
        }
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        if self.sent.fetch_add(1, Ordering::SeqCst) == 0 {
            return Ok(Submitted::new(|| Err(WorkerFault::Ended("the worker ended on it".to_owned()))));
        }
        self.inner.submit(rows, urgency)
    }
}

fn synced(shaky: &Arc<Shaky>) -> Result<(sift_sync::Report, u32), Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    let encoder: Arc<dyn Encoder> = Arc::<Shaky>::clone(shaky);
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    let report = run(&kit, asked)?;
    Ok((report, vectors(&kit)))
}

#[test]
fn a_suspected_batch_whose_control_row_cannot_be_cut_yet_is_tried_again() -> Tested {
    let shaky = Shaky::refusing(vec![WorkerFault::Crowded]);
    let (report, vectors) = synced(&shaky)?;
    assert_eq!((report.encoded, vectors, report.meaning), (3, 3, None));
    assert_eq!(shaky.controls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn a_suspected_batch_whose_control_row_is_refused_stops_the_encoding_with_the_reason() -> Tested {
    let shaky = Shaky::refusing(vec![WorkerFault::Refused("the tokenizer is damaged".to_owned())]);
    let (report, vectors) = synced(&shaky)?;
    assert_eq!((report.encoded, vectors), (0, 0));
    assert_eq!(report.meaning.as_deref(), Some("the tokenizer is damaged"));
    Ok(())
}
