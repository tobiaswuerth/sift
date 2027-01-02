use std::sync::Arc;
use std::time::Duration;

use sift_encode::{AgentSite, Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkerFault};
use sift_proto::calls::ModelCall;
use sift_proto::worker::ModelKind;
use sift_sync::Plan;
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::memory::refuse_a_write;
use sift_testkit::tiny::row_words;

use crate::answering::{AgentSide, HANG, agent, model_at};
use crate::joining::craft_scattered;
use crate::support::{plan, put, run, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const HOUR: Duration = Duration::from_secs(3_600);
const DOCUMENTS: usize = 100;

pub(crate) fn linked(
    folder: &std::path::Path,
    site: AgentSite,
) -> Result<Arc<dyn Encoder>, Box<dyn std::error::Error>> {
    let words = row_words(folder)?;
    Ok(Arc::new(model_at(site, ModelKind::Embedding).doing(words)))
}

fn all_but_the_first(side: &mut AgentSide) -> Result<ModelCall, Box<dyn std::error::Error>> {
    let first = side.calls.recv_timeout(HANG)?;
    for _ in 1..DOCUMENTS {
        let call = side.calls.recv_timeout(HANG)?;
        side.answer(&call)?;
    }
    Ok(first)
}

#[test]
fn an_answered_call_is_settled_and_the_pass_goes_on_while_the_oldest_still_waits() -> Tested {
    let folder = tempfile::tempdir()?;
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let (site, mut answering) = agent(ModelKind::Embedding)?;
    let encoder = linked(folder.path(), site)?;
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(DOCUMENTS, EVERY) };
    let report = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let running = scope.spawn(|| run(&kit, asked));
        let served = all_but_the_first(&mut answering).and_then(|first| answering.answer(&first));
        if served.is_err() {
            drop(answering);
        }
        let report = running.join().map_err(|_broke| "the sync broke")?;
        served?;
        Ok(report?)
    })?;
    assert_eq!((report.encoded, vectors(&kit)), (100, 100));
    Ok(())
}

struct HeldByAnAgent {
    known: Fake,
    asked: Arc<dyn Encoder>,
}

impl ModelSeam for HeldByAnAgent {
    fn told(&self) -> ModelTold {
        self.known.told()
    }

    fn standing(&self) -> ModelStanding {
        self.known.standing()
    }
}

impl Encoder for HeldByAnAgent {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.known.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        self.asked.submit(rows, urgency)
    }
}

#[test]
fn a_join_that_cannot_be_written_ends_the_sync_while_the_model_still_holds_its_first_call() -> Tested {
    let folder = tempfile::tempdir()?;
    let kit = Kit::new()?;
    craft_scattered(&kit.collection, 0)?;
    refuse_a_write(&kit.files.faults, ".vec-");
    let (site, answering) = agent(ModelKind::Embedding)?;
    let encoder = HeldByAnAgent { known: Fake::new("m"), asked: linked(folder.path(), site)? };
    let planned = Plan { encoder: Some(at_hand(Arc::new(encoder))), dimensions: Some(8), ..plan(1, HOUR) };
    let ended = run(&kit, planned);
    drop(answering);
    let refused = ended.err().ok_or("the join was refused")?.to_string();
    assert!(refused.ends_with("the fake files refused this write"), "{refused}");
    Ok(())
}
