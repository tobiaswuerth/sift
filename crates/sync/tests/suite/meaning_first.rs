use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::scope;
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkerFault};
use sift_sync::lent::Lent;
use sift_testkit::clock::until;
use sift_testkit::encoder::Fake;
use sift_testkit::latch::Latch;

use crate::reading_rig::{ReadingRig, begun, ended, reading_rig, texts, texts_of};

type Tested<T = ()> = Result<T, Box<dyn std::error::Error>>;

const LOOKS_WAITED: usize = 20;
const HELD_AT_MOST: Duration = Duration::from_secs(9);

struct Stepped {
    inner: Fake,
    sent: AtomicU64,
    first: Arc<Latch>,
    later: Arc<Latch>,
}

impl ModelSeam for Stepped {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        self.inner.standing()
    }
}

impl Encoder for Stepped {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let pending = self.inner.submit(rows, urgency)?;
        let begins = self.sent.fetch_add(1, Ordering::SeqCst) == 0;
        let latch = Arc::clone(if begins { &self.first } else { &self.later });
        Ok(Submitted::new(move || {
            latch.closed_after(HELD_AT_MOST);
            pending.finish()
        }))
    }
}

#[test]
fn all_but_the_pages_is_told_while_passages_of_pages_read_since_are_still_encoded() -> Tested {
    let (first, later) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
    let (inner, sent) = (Fake::new("m"), AtomicU64::default());
    let stepped = Stepped { inner, sent, first: Arc::clone(&first), later: Arc::clone(&later) };
    let rig = ReadingRig { encoder: Some(Lent::kept(Arc::new(stepped))), ..reading_rig(2)? };
    rig.kit.tree.put("note.md", "the ferry leaves at noon");
    for name in ["a.aa", "b.aa"] {
        rig.scanned(name, 1)?;
        rig.holding(name, &[1])?;
    }
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| !locked(&rig.words).is_empty());
        rig.line.let_go("a.aa", 1);
        until(|| texts(&rig, "a.aa").is_ok_and(|held| held == texts_of("a.aa", [1])));
        first.release();
        until(|| !locked(&rig.settled).is_empty());
        let told = locked(&rig.settled).first().map(|report| (report.encoded, report.reading.held.pages_left));
        later.release();
        let encoded = || {
            let snapshot = rig.kit.collection.snapshot();
            snapshot.parts().len() > 1 && snapshot.parts().iter().all(|part| !part.vectors.is_empty())
        };
        until(encoded);
        rig.looks.store(0, Ordering::SeqCst);
        until(|| rig.looks.load(Ordering::SeqCst) > LOOKS_WAITED);
        rig.line.let_go("b.aa", 1);
        ended(reading).map(|report| (told, report.passages, report.encoded))
    })?;
    assert_eq!(told, (Some((1, 1)), 5, 5), "the note, and what two pages hold");
    assert_eq!(locked(&rig.settled).len(), 1, "it is told once, also when nothing but pages is left after that");
    Ok(())
}
