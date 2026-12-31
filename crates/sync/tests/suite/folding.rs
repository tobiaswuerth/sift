use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Clock;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::catalog::{Entry, State};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Layered, catalog_name};
use sift_sync::sync;
use sift_testkit::catalogs::encoded;
use sift_testkit::kit::Kit;
use sift_testkit::memory::largest_write;
use sift_testkit::tree::Tree;

use crate::rig::Rig;
use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const BLOCK: u64 = 64 << 10;
const SMALL_LAYERS: usize = 28;

fn gone(layer: u64, number: u64) -> Entry {
    Entry { path: format!("left/{layer:02}/a-note-that-was-removed-long-ago-{number:06}.md"), state: State::Gone }
}

fn layer_more(collection: &Collection, sizes: &[u64]) -> Result<(), Failure> {
    let mut layers = Vec::new();
    for (layer, size) in (0_u64..).zip(sizes) {
        let entries: Vec<Entry> = (0..*size).map(|number| gone(layer, number)).collect();
        let id = collection.fresh();
        let imprint = collection.files().place(&catalog_name(id), &encoded(&entries)?)?;
        layers.push(Layered { id, imprint });
    }
    let turn = collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    manifest.catalogs.append(&mut layers);
    turn.publish(manifest).map(drop)
}

fn sizes(large: u64) -> Vec<u64> {
    std::iter::repeat_n(1, SMALL_LAYERS).chain([large; 3]).collect()
}

fn rows(collection: &Collection) -> Vec<u64> {
    collection.snapshot().catalog().layers().iter().map(|layer| layer.rows()).collect()
}

fn live(collection: &Collection) -> Result<Vec<String>, Failure> {
    let mut paths = Vec::new();
    collection.snapshot().catalog().scan(collection.working(), "", &mut |entry| {
        paths.push(entry.path);
        true
    })?;
    Ok(paths)
}

#[derive(Debug, PartialEq, Eq)]
struct Folded {
    layers: usize,
    newest: Option<u64>,
    largest: u64,
    reads: u64,
}

fn folded(large: u64) -> Result<Folded, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("first.txt", "a note that was here before");
    kit.sync()?;
    layer_more(&kit.collection, &sizes(large))?;
    let files = Arc::new(kit.files.faults.restarted());
    let again = kit.again(&files)?;
    again.tree.put("new.txt", "a note that came today");
    let before = files.faults.reads();
    again.sync()?;
    let reads = files.faults.reads().saturating_sub(before);
    let held = rows(&again.collection);
    Ok(Folded { layers: held.len(), newest: held.last().copied(), largest: largest_write(&files.faults), reads })
}

#[test]
fn a_fold_reads_and_writes_its_layers_in_pieces_of_one_block_however_many_rows_it_folds() -> Tested {
    assert_eq!(folded(1_500)?, Folded { layers: 30, newest: Some(4_501), largest: BLOCK, reads: 100 });
    assert_eq!(folded(4_000)?, Folded { layers: 30, newest: Some(12_001), largest: BLOCK, reads: 106 });
    Ok(())
}

#[test]
fn a_fold_that_leaves_no_row_leaves_no_layer_and_no_draft() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("left.bin", "");
    for round in 0..2 {
        kit.tree.put("note.txt", &format!("a note in its draft {round}"));
        kit.sync()?;
        kit.tree.remove("note.txt");
        kit.sync()?;
    }
    let drafted = |path: &PathBuf| path.components().any(|part| part.as_os_str() == "tmp");
    let drafts: Vec<PathBuf> = kit.files.faults.paths().into_iter().filter(drafted).collect();
    assert_eq!((rows(&kit.collection), drafts), (Vec::<u64>::new(), Vec::<PathBuf>::new()));
    Ok(())
}

#[test]
fn four_layers_of_one_size_fold_into_one_on_a_disk_and_leave_no_draft() -> Tested {
    let folder = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::from(Arc::clone(&clock)));
    let collection =
        Arc::new(Collection::open(Arc::clone(&files), Arc::clone(&clock), folder.path(), Arc::new(Alone))?);
    let (pool, tree) = (Pool::start(2, clock)?, Arc::new(Tree::default()));
    let mut layers = Vec::new();
    for number in 0..4 {
        tree.put(&format!("note-{number}.txt"), &format!("a note of its own, number {number}"));
        sync(&pool, &collection, Arc::<Tree>::clone(&tree), plan(3, Duration::from_secs(60)))?;
        layers.push(rows(&collection));
    }
    assert_eq!(layers, [vec![1], vec![1, 1], vec![1, 1, 1], vec![4]]);
    assert_eq!(live(&collection)?, ["note-0.txt", "note-1.txt", "note-2.txt", "note-3.txt"]);
    assert_eq!(files.list(&folder.path().join("tmp"))?, Vec::<String>::new());
    assert_eq!(pool.close().map_err(|stuck| stuck.to_string()), Ok(()));
    Ok(())
}

fn before_a_fold() -> Result<Arc<Rig>, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    rig.tree.put("first.txt", "a note that was here before");
    rig.sync(3)?;
    layer_more(&rig.collection, &sizes(40))?;
    rig.tree.put("new.txt", "a note that came today");
    Ok(rig)
}

fn fold_changes() -> Result<u64, Box<dyn std::error::Error>> {
    let rig = before_a_fold()?;
    let (began, ended) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let (files, at_draft, at_manifest) = (Arc::clone(&rig.files), Arc::clone(&began), Arc::clone(&ended));
    rig.files.arm(
        "catalog-",
        1,
        Box::new(move || {
            at_draft.store(files.inner.faults.changes(), Ordering::SeqCst);
            let inner = Arc::clone(&files.inner);
            files.arm(
                "MANIFEST",
                0,
                Box::new(move || {
                    at_manifest.store(inner.faults.changes(), Ordering::SeqCst);
                    Ok(())
                }),
            );
            Ok(())
        }),
    );
    rig.sync(3)?;
    assert_eq!(rows(&rig.collection).len(), 30);
    Ok(ended.load(Ordering::SeqCst).saturating_sub(began.load(Ordering::SeqCst)))
}

#[test]
fn a_fold_broken_by_a_refused_write_leaves_the_catalog_as_it_was_and_the_next_sync_folds() -> Tested {
    let changes = fold_changes()?;
    assert_eq!(changes, 13, "the writes of one fold, from its draft to the removal of the new layer it took in");
    for write in 0..changes {
        let rig = before_a_fold()?;
        let before = rig.collection.snapshot().manifest().clone();
        let inner = Arc::clone(&rig.files.inner);
        rig.files.arm(
            "catalog-",
            1,
            Box::new(move || {
                inner.faults.refuse_at(inner.faults.changes().saturating_add(write));
                Ok(())
            }),
        );
        let ended = rig.sync(3);
        assert!(matches!(ended, Err(Failure::Refused { .. })), "write {write}: {ended:?}");
        assert_eq!(rig.collection.snapshot().manifest(), &before, "write {write}");
        assert_eq!(live(&rig.collection)?, ["first.txt"], "write {write}");
        rig.sync(3)?;
        assert_eq!(rows(&rig.collection).len(), 30, "write {write}");
        assert_eq!(live(&rig.collection)?, ["first.txt", "new.txt"], "write {write}");
    }
    Ok(())
}
