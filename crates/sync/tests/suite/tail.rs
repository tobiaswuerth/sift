use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::wide;
use sift_encode::{Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkerFault};
use sift_index::collection::Collection;
use sift_index::scan::covered;
use sift_sync::Heard;
use sift_sync::merge::due_join;
use sift_testkit::encoder::Fake;

use crate::joining::assert_whole;
use crate::observed::{Observed, Published, wait};
use crate::support::{put, sized};

type Tested = Result<(), Box<dyn std::error::Error>>;

const ROUNDS: u64 = 2;
const SEGMENTS: usize = 6;
const SEGMENT_ROWS: usize = 200;
const PASSAGES: usize = SEGMENTS * SEGMENT_ROWS;
const WITH_THE_MODEL: usize = 2;

#[derive(Clone, Copy, Debug)]
struct Holding {
    files: usize,
    whole: bool,
}

struct Followed {
    inner: Fake,
    collection: Arc<Collection>,
    published: Arc<Published>,
    rounds: Arc<AtomicU64>,
    with_it: Arc<AtomicUsize>,
    fed: Mutex<usize>,
    at_the_last: Mutex<Vec<Holding>>,
}

impl ModelSeam for Followed {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        let standing = self.inner.standing();
        let roomy = self.with_it.load(Ordering::SeqCst) < WITH_THE_MODEL;
        ModelStanding { roomy, ..standing }
    }
}

impl Encoder for Followed {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let seen = self.rounds.load(Ordering::SeqCst).saturating_add(ROUNDS);
        wait(&self.published, || {
            self.rounds.load(Ordering::SeqCst) >= seen && due_join(&self.collection.snapshot(), &|_| false).is_none()
        });
        let mut fed = locked(&self.fed);
        *fed = fed.saturating_add(rows.len());
        if *fed == PASSAGES {
            *locked(&self.at_the_last) = holdings(&self.collection);
        }
        drop(fed);
        let pending = self.inner.submit(rows, urgency)?;
        self.with_it.fetch_add(1, Ordering::SeqCst);
        let with_it = Arc::clone(&self.with_it);
        Ok(Submitted::new(move || {
            let answered = pending.finish();
            with_it.fetch_sub(1, Ordering::SeqCst);
            answered
        }))
    }
}

fn holdings(collection: &Collection) -> Vec<Holding> {
    let snapshot = collection.snapshot();
    let holding = snapshot
        .parts()
        .iter()
        .map(|part| Holding { files: part.vectors.len(), whole: covered(&part.vectors) == part.opened.rows.count() });
    holding.collect()
}

#[test]
fn as_the_last_passage_is_encoded_no_segment_owes_a_fold_but_those_with_the_model() -> Tested {
    let observed = Observed::new()?;
    let Observed { kit, published } = &observed;
    put(kit, 0, PASSAGES);
    sized(kit, SEGMENT_ROWS)?;
    let rounds = Arc::new(AtomicU64::default());
    let followed = Arc::new(Followed {
        inner: Fake::new("m"),
        collection: Arc::clone(&kit.collection),
        published: Arc::clone(published),
        rounds: Arc::clone(&rounds),
        with_it: Arc::default(),
        fed: Mutex::default(),
        at_the_last: Mutex::default(),
    });
    let hear = |heard: Heard| {
        rounds.fetch_add(u64::from(matches!(heard, Heard::Stages(_))), Ordering::SeqCst);
    };
    let encoder: Arc<dyn Encoder> = Arc::<Followed>::clone(&followed);
    let report = observed.synced(SEGMENT_ROWS, encoder, &hear)?;
    assert_eq!((report.encoded, published.overdue.load(Ordering::SeqCst)), (wide(PASSAGES), 0));
    let held = locked(&followed.at_the_last).clone();
    let whole: Vec<usize> = held.iter().filter(|holding| holding.whole).map(|holding| holding.files).collect();
    assert!(whole.len() >= SEGMENTS.saturating_sub(WITH_THE_MODEL), "{held:?}");
    assert_eq!(whole, vec![1; whole.len()], "{held:?}");
    assert_whole(kit)
}
