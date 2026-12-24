use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_core::time::{Clock, Deadline, Moment};
use sift_index::collection::{Collection, MOST_LOSSES, retried, turn_within};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Attached, Buried, Manifest, Segment, catalog_name, dead_name, vector_name};
use sift_testkit::clock::until;
use sift_testkit::latch::Latch;

use crate::opening::published;
use crate::rig::{FOLDER, Rig, Tested, segment, text_path};
use crate::vectors::vectored;

#[test]
fn a_collection_forsakes_a_file_only_once_it_has_proven_it_unusable() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (one, other) = (segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?);
    collection.turn().publish(Manifest { segments: vec![one.clone(), other.clone()], ..Manifest::default() })?;
    let deadline = rig.io().deadline;
    let accused = Failure::Damaged(text_path(one.id));
    assert!(!collection.turn().forsake(&accused, deadline), "a whole file is kept");
    assert!(!collection.turn().forsake(&Failure::Damaged(text_path(99)), deadline), "no file of the store");
    assert!(!collection.turn().forsake(&Failure::Late(text_path(one.id)), deadline), "no damage");
    assert_eq!((collection.snapshot().parts().len(), collection.turn().losses()), (2, 0));
    rig.files.faults.damage(&text_path(one.id), 30);
    assert!(collection.turn().forsake(&accused, deadline));
    let now = collection.snapshot();
    assert_eq!(now.damaged(), std::slice::from_ref(&accused));
    assert_eq!(now.manifest().segments.as_slice(), std::slice::from_ref(&other));
    assert_eq!((now.manifest().lacking, now.parts().len(), collection.turn().losses()), (true, 1, 1));
    assert!(collection.turn().forsake(&accused, deadline), "a file left out stays left out");
    assert_eq!((collection.snapshot().damaged().len(), collection.turn().losses()), (1, 1));
    Ok(())
}

#[test]
fn a_forsaken_vector_file_leaves_its_segment_and_a_forsaken_catalog_layer_an_empty_catalog() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (first, published) = published(&collection)?;
    let attached =
        collection.files().place(&vector_name(first.id, 6), &vectored(0, 8, &[vec![1.0; 8], vec![1.0; 8]]))?;
    let encoded = Segment { parts: vec![Attached { id: 6, first: 0, rows: 2, imprint: attached }], ..first.clone() };
    let manifest = Manifest { segments: vec![encoded], documents: 3, ..published.manifest().clone() };
    let layer = manifest.catalogs.first().map(|layer| layer.id).ok_or("a layer")?;
    collection.turn().publish(manifest)?;
    let deadline = rig.io().deadline;
    let vectors = Path::new(FOLDER).join(vector_name(first.id, 6));
    rig.files.faults.damage(&vectors, 30);
    assert!(collection.turn().forsake(&Failure::Damaged(vectors.clone()), deadline));
    let bare = collection.snapshot();
    assert_eq!(bare.manifest().segments.as_slice(), std::slice::from_ref(&first));
    assert_eq!((bare.manifest().lacking, bare.parts().first().map(|part| part.vectors.len())), (false, Some(0)));
    let catalog = Path::new(FOLDER).join(catalog_name(layer));
    rig.files.remove(&catalog)?;
    assert!(collection.turn().forsake(&Failure::Missing(catalog.clone()), deadline));
    let emptied = collection.snapshot();
    assert_eq!(emptied.damaged(), [Failure::Damaged(vectors), Failure::Missing(catalog)]);
    assert_eq!(
        (emptied.manifest().catalogs.len(), emptied.manifest().documents, emptied.manifest().lacking),
        (0, 0, true)
    );
    assert_eq!((emptied.catalog().layers().len(), emptied.parts().len(), collection.turn().losses()), (0, 1, 2));
    Ok(())
}

#[test]
fn a_publish_names_a_lost_vector_file_until_every_row_of_its_segment_has_a_vector_again() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let bare = segment(&collection, &["alpha", "beta"])?;
    let other = segment(&collection, &["gamma"])?;
    let vectors = |id: u64, first: u32, count: usize| -> Result<Attached, Failure> {
        let packed = vectored(first, 8, &vec![vec![1.0; 8]; count]);
        let imprint = collection.files().place(&vector_name(bare.id, id), &packed)?;
        Ok(Attached { id, first, rows: thin(count), imprint })
    };
    let holding = |parts: Vec<Attached>| Manifest {
        segments: vec![Segment { parts, ..bare.clone() }, other.clone()],
        ..Manifest::default()
    };
    collection.turn().publish(holding(vec![vectors(6, 0, 2)?]))?;
    let lost = Path::new(FOLDER).join(vector_name(bare.id, 6));
    rig.files.faults.damage(&lost, 30);
    assert!(collection.turn().forsake(&Failure::Damaged(lost.clone()), rig.io().deadline));
    let without = collection.turn().publish(holding(Vec::new()))?;
    assert_eq!((without.damaged(), without.manifest().lacking), ([Failure::Damaged(lost.clone())].as_slice(), false));
    let half = vectors(7, 0, 1)?;
    let halfway = collection.turn().publish(holding(vec![half]))?;
    assert_eq!(halfway.damaged(), [Failure::Damaged(lost)]);
    let whole = collection.turn().publish(holding(vec![half, vectors(8, 1, 1)?]))?;
    assert_eq!(whole.damaged(), []);
    Ok(())
}

#[test]
fn a_lost_vector_file_stays_named_when_its_segment_is_merged_before_it_has_vectors_again() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (bare, merged) = (segment(&collection, &["alpha", "beta"])?, segment(&collection, &["alpha", "beta"])?);
    let vectors = |segment: &Segment, id: u64| -> Result<Segment, Failure> {
        let packed = vectored(0, 8, &vec![vec![1.0; 8]; 2]);
        let imprint = collection.files().place(&vector_name(segment.id, id), &packed)?;
        Ok(Segment { parts: vec![Attached { id, first: 0, rows: 2, imprint }], ..segment.clone() })
    };
    let holding = |segment: Segment| Manifest { segments: vec![segment], ..Manifest::default() };
    collection.turn().publish(holding(vectors(&bare, 6)?))?;
    let lost = Path::new(FOLDER).join(vector_name(bare.id, 6));
    rig.files.faults.damage(&lost, 30);
    assert!(collection.turn().forsake(&Failure::Damaged(lost.clone()), rig.io().deadline));
    let merging = collection.turn().publish(holding(merged.clone()))?;
    assert_eq!((merging.damaged(), merging.manifest().lacking), ([Failure::Damaged(lost)].as_slice(), false));
    let encoded = collection.turn().publish(holding(vectors(&merged, 7)?))?;
    assert_eq!((encoded.damaged(), encoded.parts().len()), ([].as_slice(), 1));
    Ok(())
}

#[test]
fn a_publish_keeps_the_names_of_the_lost_files_for_as_long_as_the_mark_stands() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (one, other) = (segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?);
    collection.turn().publish(Manifest { segments: vec![one.clone(), other], ..Manifest::default() })?;
    let accused = Failure::Damaged(text_path(one.id));
    rig.files.faults.damage(&text_path(one.id), 30);
    assert!(collection.turn().forsake(&accused, rig.io().deadline));
    let lacking = collection.snapshot().manifest().clone();
    let midway = collection.turn().publish(lacking.clone())?;
    assert_eq!((midway.manifest().lacking, midway.damaged()), (true, std::slice::from_ref(&accused)));
    let healed = collection.turn().publish(Manifest { lacking: false, ..lacking })?;
    assert_eq!((healed.manifest().lacking, healed.damaged().len(), healed.parts().len()), (false, 0, 1));
    Ok(())
}

#[test]
fn an_attempt_is_made_again_for_each_loss_and_at_most_sixteen_times() {
    for (losses, made) in [(0_u32, 1_u32), (1, 2), (3, 4), (MOST_LOSSES, 17), (u32::MAX, 17)] {
        let attempts = Cell::new(0_u32);
        let attempt = || {
            attempts.set(attempts.get().saturating_add(1));
            attempts.get()
        };
        let last = retried(attempt, |number| *number <= losses);
        assert_eq!((last, attempts.get()), (made, made), "{losses} losses");
    }
}

#[test]
fn a_forsaken_dead_row_file_costs_its_segment() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (mut one, other) = (segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?);
    let rows = packed(&[Tagged { tag: "rows", bytes: &RowSet::empty(one.rows).encode() }]);
    let buried = collection.files().place(&dead_name(one.id, 5), &rows)?;
    one.dead = Some(Buried { version: 5, imprint: buried });
    collection.turn().publish(Manifest { segments: vec![one.clone(), other.clone()], ..Manifest::default() })?;
    let dead = Path::new(FOLDER).join(dead_name(one.id, 5));
    rig.files.remove(&dead)?;
    assert!(collection.turn().forsake(&Failure::Missing(dead.clone()), rig.io().deadline));
    let now = collection.snapshot();
    assert_eq!((now.manifest().segments.as_slice(), now.manifest().lacking), ([other].as_slice(), true));
    assert_eq!(now.damaged(), [Failure::Missing(dead)]);
    Ok(())
}

const A_MINUTE: Duration = Duration::from_mins(1);

#[derive(Default)]
struct Watched {
    taken: AtomicBool,
    looked: Latch,
}

impl Clock for Watched {
    fn now(&self) -> Moment {
        if self.taken.load(Ordering::SeqCst) {
            self.looked.release();
        }
        Moment::default()
    }

    fn rest(&self, _span: Duration) {}
}

fn handed_over<T>(collection: &Collection, clock: &Watched, waited: impl FnOnce() -> T) -> T {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let publishing = collection.turn();
            clock.taken.store(true, Ordering::SeqCst);
            assert!(!clock.looked.closed_after(A_MINUTE), "somebody waits for the turn");
            drop(publishing);
        });
        until(|| clock.taken.load(Ordering::SeqCst));
        waited()
    })
}

#[test]
fn a_taken_turn_is_waited_for_until_it_is_free_and_no_longer_than_the_deadline() -> Tested {
    let clock = Arc::new(Watched::default());
    let timing: Arc<dyn Clock> = Arc::<Watched>::clone(&clock);
    let collection = Collection::open(Rig::new().files, timing, Path::new(FOLDER), Arc::new(Alone))?;
    let now = Deadline::within(clock.as_ref(), Duration::ZERO);
    let losses = |deadline| turn_within(&collection, deadline).map(|turn| turn.losses());
    let held = collection.turn();
    assert_eq!(losses(now), None, "the turn is taken and the time is up");
    drop(held);
    assert_eq!(losses(now), Some(0), "a free turn is given though the time is up");
    let waited = || losses(Deadline::never());
    let given = handed_over(&collection, &clock, waited);
    assert_eq!(given, Some(0), "the turn is given once its holder lets it go");
    Ok(())
}

#[test]
fn a_turn_without_a_deadline_is_waited_for_until_its_holder_lets_it_go() -> Tested {
    let clock = Arc::new(Watched::default());
    let timing: Arc<dyn Clock> = Arc::<Watched>::clone(&clock);
    let collection = Collection::open(Rig::new().files, timing, Path::new(FOLDER), Arc::new(Alone))?;
    let waited = || collection.turn().losses();
    assert_eq!(handed_over(&collection, &clock, waited), 0);
    Ok(())
}
