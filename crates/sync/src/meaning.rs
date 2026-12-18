use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::{at, thin, wide};
use sift_encode::{Encoder, Urgency, vectors};
use sift_index::collection::Collection;
use sift_index::lexicon::Place;
use sift_index::scan::covered;
use sift_index::snapshot::Opened;
use sift_index::vectors::vectored;
use sift_sched::chain::{By, Chain, Emit, Report as Stage, Spec};
use sift_sched::pool::{Pool, alongside};
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, vector_name};

const CHUNK: u32 = 256;
const ENCODE: usize = 2;
const PATIENCE: Duration = Duration::from_millis(20);
const AIM: Duration = Duration::from_millis(200);
const FIRST: u64 = 1 << 14;
const LEAST: u64 = 1 << 11;
const MOST: u64 = 1 << 18;
const ROOMS: [u64; 3] = [1 << 20, 64 << 20, 1 << 22];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meaning {
    pub encoded: u64,
    pub stages: Vec<Stage>,
    pub elapsed: Duration,
    pub failed: Option<String>,
}

struct Work {
    segment: Arc<Opened>,
    first: u32,
    count: u32,
    texts: Vec<String>,
    ids: Vec<u32>,
}

type Encoded = BTreeMap<u64, BTreeMap<u32, Vec<f32>>>;

struct Run {
    collection: Arc<Collection>,
    encoder: Arc<dyn Encoder>,
    done: Mutex<Encoded>,
    failed: Mutex<Option<String>>,
    stop: AtomicBool,
    encoded: AtomicU64,
}

impl Run {
    fn fail(&self, reason: String) {
        locked(&self.failed).get_or_insert(reason);
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Encodes the passages of `collection` that have no vector yet. `seen` is told the stages as the pass begins and,
/// every `every` while it runs, when the rows encoded since are attached and published.
pub fn encoded(
    pool: &Pool,
    collection: &Arc<Collection>,
    encoder: &Arc<dyn Encoder>,
    every: Duration,
    seen: &(dyn Fn(Vec<Stage>) + Sync),
) -> Result<Meaning, Failure> {
    let started = collection.clock().now();
    let snapshot = collection.snapshot();
    let key = encoder.model().weights;
    if snapshot.manifest().encoder.is_some_and(|held| held != key) {
        let reason = "its vectors come from another model: sync with that model, or into a new store".to_owned();
        return Err(Failure::Refused { path: collection.folder().to_owned(), reason });
    }
    let run = Arc::new(Run {
        collection: Arc::clone(collection),
        encoder: Arc::clone(encoder),
        done: Mutex::default(),
        failed: Mutex::default(),
        stop: AtomicBool::new(false),
        encoded: AtomicU64::new(0),
    });
    let chain = pool.chain(stages(&run));
    seen(chain.report());
    let mut smallest: Vec<_> = snapshot.parts().iter().collect();
    smallest.sort_by_key(|part| part.opened.lexicon.rows());
    for part in smallest {
        let rows = part.opened.lexicon.rows();
        for first in (covered(&part.vectors)..rows).step_by(at(CHUNK)) {
            let segment = Arc::clone(&part.opened);
            let count = CHUNK.min(rows - first);
            chain.feed(0, Work { segment, first, count, texts: Vec::new(), ids: Vec::new() }, 1);
        }
    }
    let (_, published) = alongside(vec![|| taken(&run, &chain)], || {
        let mut published = Ok(());
        while published.is_ok() && !chain.wait_dry(every) {
            published = attached(&run);
            seen(chain.report());
        }
        run.stop.store(true, Ordering::SeqCst);
        published
    });
    pool.release(&chain);
    if let Some(reason) = chain.broken() {
        run.fail(format!("the encoding stopped on an internal error: {reason}"));
    }
    published?;
    attached(&run)?;
    Ok(Meaning {
        encoded: run.encoded.load(Ordering::SeqCst),
        stages: chain.report(),
        elapsed: collection.clock().now().since(started),
        failed: locked(&run.failed).take(),
    })
}

fn stages(run: &Arc<Run>) -> Vec<Spec<Work>> {
    let (reading, cutting) = (Arc::clone(run), Arc::clone(run));
    let [passages, tokens, batches] = ROOMS;
    vec![
        Spec { name: "passages", room: passages, by: By::Pool(Box::new(move |work, emit| read(&reading, work, emit))) },
        Spec { name: "tokenize", room: tokens, by: By::Pool(Box::new(move |work, emit| cut(&cutting, &work, emit))) },
        Spec { name: "encode", room: batches, by: By::Lease },
    ]
}

fn read(run: &Run, mut work: Work, emit: &mut Emit<Work>) {
    let io = run.collection.patient();
    let segment = Arc::clone(&work.segment);
    let places: Vec<Place> =
        (work.first..work.first + work.count).map(|row| segment.lexicon.place(row).unwrap_or_default()).collect();
    let mut unders = Vec::with_capacity(places.len());
    for run in places.chunk_by(|one, other| one.content == other.content) {
        let (content, lines) = (run.first().map_or(0, |place| place.content), run.iter().map(|place| place.first_line));
        let found = segment.texts.unders(content, &lines.collect::<Vec<_>>());
        unders.extend(found.into_iter().map(|under| under.join(" > ")));
    }
    for (place, under) in places.iter().zip(unders) {
        let lines = match segment.texts.passage(io, *place) {
            Ok(lines) => lines,
            Err(failure) => return run.fail(failure.to_string()),
        };
        let text = lines.join("\n");
        work.texts.push(if under.is_empty() { text } else { format!("{under}\n{text}") });
    }
    let weight = wide(work.texts.iter().map(String::len).sum());
    emit.on(work, weight);
}

fn cut(run: &Run, work: &Work, emit: &mut Emit<Work>) {
    let mut cut = Vec::with_capacity(work.texts.len());
    for (row, text) in (work.first..).zip(&work.texts) {
        match run.encoder.tokens(text, false) {
            Ok(ids) => cut.push((row, ids)),
            Err(reason) => return run.fail(reason),
        }
    }
    cut.sort_by_key(|(_, ids)| ids.len());
    for (first, ids) in cut {
        let weight = wide(ids.len());
        let segment = Arc::clone(&work.segment);
        emit.on(Work { segment, first, count: 1, texts: Vec::new(), ids }, weight);
    }
}

fn taken(run: &Run, chain: &Arc<Chain<Work>>) {
    let mut budget = FIRST;
    while !run.stop.load(Ordering::SeqCst) {
        let fits = |taken: &[(Work, u64)], next: &(Work, u64)| {
            let longest = taken.iter().map(|(_, weight)| *weight).max().unwrap_or(0).max(next.1);
            wide(taken.len() + 1) * longest <= budget
        };
        if let Some(lease) = chain.lease(ENCODE, PATIENCE, &fits) {
            let rows: Vec<Vec<u32>> = lease.units().iter().map(|(work, _)| work.ids.clone()).collect();
            let area = wide(rows.len()) * rows.iter().map(|row| wide(row.len())).max().unwrap_or(1);
            let started = run.collection.clock().now();
            match vectors(run.encoder.as_ref(), rows, Urgency::Bulk) {
                Ok(vectors) => {
                    let mut done = locked(&run.done);
                    for ((work, _), vector) in lease.units().iter().zip(vectors) {
                        done.entry(work.segment.id).or_default().insert(work.first, vector);
                    }
                    drop(done);
                    lease.done(Vec::new());
                    budget = tuned(area, run.collection.clock().now().since(started));
                }
                Err(reason) => run.fail(reason),
            }
        }
    }
    // A failed run must not wait for the publish interval: halting drops what is queued, which wakes the sync.
    chain.halt();
}

fn tuned(area: u64, spent: Duration) -> u64 {
    let nanos = u64::try_from(spent.as_nanos()).unwrap_or(u64::MAX).max(1);
    let aim = u64::try_from(AIM.as_nanos()).unwrap_or(u64::MAX);
    (u128::from(area) * u128::from(aim) / u128::from(nanos)).try_into().unwrap_or(MOST).clamp(LEAST, MOST)
}

fn attached(run: &Run) -> Result<(), Failure> {
    let before = run.collection.snapshot();
    let mut manifest = before.manifest().clone();
    let mut done = locked(&run.done);
    let width = run.encoder.model().width;
    let mut added = 0;
    for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
        let first = covered(&part.vectors);
        let rows = done.entry(segment.id).or_default();
        let ready: Vec<Vec<f32>> = (first..segment.rows).map_while(|row| rows.remove(&row)).collect();
        if !ready.is_empty() {
            let id = run.collection.fresh();
            run.collection.place(&vector_name(segment.id, id), &vectored(first, width, &ready))?;
            segment.parts.push(Attached { id, first, rows: thin(ready.len()) });
            added += wide(ready.len());
        }
    }
    drop(done);
    if added > 0 {
        manifest.encoder = Some(run.encoder.model().weights);
        run.collection.publish(manifest)?;
        run.encoded.fetch_add(added, Ordering::SeqCst);
    }
    Ok(())
}
