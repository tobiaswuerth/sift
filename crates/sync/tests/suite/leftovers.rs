use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::num::wide;
use sift_encode::{Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkerFault};
use sift_index::collection::Collection;
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, name};
use sift_sync::merge::merges;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::{Plan, sync, watched};
use sift_testkit::encoder::{Fake, Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::rests::{await_in_time, listed};
use crate::rig::Rig;
use crate::support::{plan, put, sized};

type Tested = Result<(), Box<dyn std::error::Error>>;

const STEPS: usize = 7;
const PASSAGES: usize = 800;
const ROUNDS: usize = 2;
const ROWS_A_BATCH: u32 = 20;
const MOST_LEFT: usize = 4;

fn states(files: &Memory) -> usize {
    files.faults.paths().iter().filter(|path| path.to_string_lossy().contains("MANIFEST")).count()
}

struct Stepwise {
    tree: Arc<Tree>,
    files: Arc<Memory>,
    collection: Arc<Collection>,
    most: AtomicUsize,
}

impl Source for Stepwise {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let before = (1..STEPS).find(|number| path == step(*number)).map(|number| step(number.saturating_sub(1)));
        if let Some(before) = before {
            await_in_time(|| listed(&self.collection, &before));
        }
        self.most.fetch_max(states(&self.files), Ordering::SeqCst);
        self.tree.read(path, from, most)
    }
}

fn step(number: usize) -> String {
    format!("s{number}.txt")
}

fn unnamed(kit: &Kit, manifest: &Manifest) -> Vec<String> {
    let named = manifest.names();
    let held = kit.files.faults.paths().into_iter().map(|path| path.to_string_lossy().replace('\\', "/"));
    held.filter_map(|path| path.strip_prefix("store/").map(str::to_owned))
        .filter(|name| !named.contains(name))
        .collect()
}

#[test]
fn a_sync_leaves_no_file_that_its_state_does_not_name_though_layers_are_folded_and_segments_merged() -> Tested {
    let kit = Kit::new()?;
    for round in 0..24 {
        put(&kit, round, 1);
        sized(&kit, 1)?;
        kit.collection.files().sweep()?;
        let snapshot = kit.collection.snapshot();
        assert_eq!(unnamed(&kit, snapshot.manifest()), Vec::<String>::new(), "round {round}");
    }
    Ok(())
}

#[test]
fn a_sync_leaves_few_of_the_states_it_replaced_while_it_still_reads() -> Tested {
    let kit = Kit::new()?;
    (0..STEPS).for_each(|number| kit.tree.put(&step(number), &format!("ferry {number}")));
    let source = Arc::new(Stepwise {
        tree: Arc::clone(&kit.tree),
        files: Arc::clone(&kit.files),
        collection: Arc::clone(&kit.collection),
        most: AtomicUsize::new(0),
    });
    let stepped = Arc::<Stepwise>::clone(&source);
    let report = sync(&kit.pool, &kit.collection, stepped, plan(1, Duration::from_millis(1)))?;
    assert_eq!((report.added, kit.collection.snapshot().manifest().number >= wide(STEPS)), (7, true));
    let most = source.most.load(Ordering::SeqCst);
    assert!(most <= MOST_LEFT, "{most} states lay in the store at once");
    Ok(())
}

struct Paced {
    inner: Fake,
    files: Arc<Memory>,
    rounds: Arc<AtomicUsize>,
    most: AtomicUsize,
}

impl ModelSeam for Paced {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        self.inner.standing()
    }
}

impl Encoder for Paced {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let seen = self.rounds.load(Ordering::SeqCst).saturating_add(ROUNDS);
        await_in_time(|| self.rounds.load(Ordering::SeqCst) >= seen);
        self.most.fetch_max(states(&self.files), Ordering::SeqCst);
        self.inner.submit(rows, urgency)
    }
}

#[test]
fn a_sync_leaves_few_of_the_states_it_replaced_while_it_encodes() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 100, PASSAGES);
    sized(&kit, PASSAGES)?;
    let rounds = Arc::new(AtomicUsize::new(0));
    let paced = Arc::new(Paced {
        inner: Fake::with("m", Manner { most_rows: Some(ROWS_A_BATCH), ..Manner::default() }),
        files: Arc::clone(&kit.files),
        rounds: Arc::clone(&rounds),
        most: AtomicUsize::new(0),
    });
    let encoder: Arc<dyn Encoder> = Arc::<Paced>::clone(&paced);
    let before = kit.collection.snapshot().manifest().number;
    let hear = |_| {
        rounds.fetch_add(1, Ordering::SeqCst);
    };
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(PASSAGES, Duration::from_millis(1)) };
    let source: Arc<dyn Source> = Arc::<Tree>::clone(&kit.tree);
    let report = watched(&kit.pool, &kit.collection, source, planned, &hear)?;
    let published = kit.collection.snapshot().manifest().number.saturating_sub(before);
    let most = paced.most.load(Ordering::SeqCst);
    assert_eq!(report.encoded, wide(PASSAGES));
    assert!(published > 2 * wide(MOST_LEFT) && most <= MOST_LEFT, "{most} of {published} states lay in the store");
    Ok(())
}

#[test]
fn a_merge_that_is_published_leaves_no_state_but_its_own_and_the_one_it_replaced() -> Tested {
    let rig = Rig::new()?;
    for number in 0..8 {
        rig.craft(&[format!("ferry {number}")])?;
    }
    assert_eq!(states(&rig.files.inner), 8);
    assert_eq!(merges(&rig.collection)?, 1);
    let last = rig.collection.snapshot().manifest().number;
    let lying = rig.files.inner.faults.paths();
    let left = (1..=last).filter(|number| lying.contains(&Path::new("store").join(name(*number))));
    assert_eq!(left.collect::<Vec<u64>>(), [8, 9]);
    Ok(())
}
