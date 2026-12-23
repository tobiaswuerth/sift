use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::rows::RowSet;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_index::snapshot::{Seat, Snapshot};
use sift_store::catalog::{Entry, State};
use sift_store::container::{Imprint, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{
    Attached, Buried, FORMAT, Layered, Manifest, Segment, catalog_name, dead_name, lex_name, name, vector_name,
};
use sift_store::publish::publish;
use sift_testkit::catalogs::encoded;
use sift_testkit::clock::Ticking;
use sift_testkit::memory::Memory;

use crate::rig::{FOLDER, Rig, Tested, lex_path, raw, segment, text_path};
use crate::vectors::vectored;

fn held(path: &str, text: &str) -> Entry {
    let content = Some(ContentHash::of(text.as_bytes()));
    Entry { path: path.to_owned(), state: State::Held { size: 1, changed: 1, content } }
}

fn catalog() -> Vec<Entry> {
    vec![held("a.md", "# One\nalpha"), held("b.md", "# Two\nbeta"), held("copy.md", "# One\nalpha")]
}

pub(crate) fn published(collection: &Collection) -> Result<(Segment, Arc<Snapshot>), Box<dyn std::error::Error>> {
    let first = segment(collection, &["# One\nalpha", "# Two\nbeta"])?;
    let id = collection.fresh();
    let imprint = collection.files().place(&catalog_name(id), &encoded(&catalog())?)?;
    let catalogs = vec![Layered { id, imprint }];
    let manifest = Manifest { segments: vec![first.clone()], catalogs, ..Manifest::default() };
    Ok((first, collection.turn().publish(manifest)?))
}

fn listed(rig: &Rig, folder: &str) -> Result<Vec<String>, Failure> {
    rig.files.list(&Path::new(FOLDER).join(folder))
}

#[test]
fn a_published_state_is_what_a_reader_sees() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    assert_eq!(collection.snapshot().manifest(), &Manifest::default());
    assert!(collection.snapshot().parts().is_empty() && collection.snapshot().catalog().layers().is_empty());
    let (_, old) = published(&collection)?;
    assert_eq!((old.manifest().number, old.manifest().next, old.parts().len()), (1, 2, 1));
    let io = collection.working();
    assert_eq!(old.place(io, &ContentHash::of(b"# Two\nbeta"))?, Some(Seat { part: 0, content: 1 }));
    assert_eq!(old.place(io, &ContentHash::of(b"absent"))?, None);
    assert_eq!(old.places(io, &ContentHash::of(b"# Two\nbeta"))?, [Seat { part: 0, content: 1 }]);
    assert_eq!(old.catalog().holders(io, &ContentHash::of(b"# One\nalpha"), usize::MAX)?, ["a.md", "copy.md"]);
    assert_eq!(old.catalog().holders(io, &ContentHash::of(b"absent"), usize::MAX)?.len(), 0);
    let (found, absent) = (old.catalog().get(io, "b.md")?, old.catalog().get(io, "z.md")?);
    assert_eq!((found, absent), (Some(held("b.md", "# Two\nbeta")), None));
    assert_eq!(collection.clock().now(), rig.clock.now());
    assert_eq!(collection.folder(), Path::new(FOLDER));
    assert_eq!([collection.bulk().deadline, collection.working().deadline], [Deadline::never(); 2]);
    Ok(())
}

#[test]
fn the_passages_of_a_published_segment_are_read_back_under_their_headings() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (_, old) = published(&collection)?;
    let io = collection.working();
    let part = old.parts().first().ok_or("part")?;
    assert_eq!(part.opened.texts.lines(io, 0, 1, 2)?, ["# One", "alpha"]);
    let spans = part.opened.rows.spans(io, 0..part.opened.rows.count())?;
    let passages = part.opened.passages(io, &spans)?;
    assert_eq!(passages.len(), spans.len());
    assert_eq!(passages.iter().filter(|text| text.contains("alpha")).count(), 1);
    Ok(())
}

#[test]
fn a_later_state_keeps_what_readers_hold_and_a_restart_sweeps_the_rest() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (first, old) = published(&collection)?;
    let second = segment(&collection, &["gamma"])?;
    let mut dead = RowSet::empty(first.rows);
    dead.insert(1);
    let orphan = collection.fresh();
    collection.files().place(&lex_name(orphan), &raw(b"being written"))?;
    let rows = packed(&[Tagged { tag: "rows", bytes: &dead.encode() }]);
    let imprint = collection.files().place(&dead_name(first.id, 7), &rows)?;
    let segments = vec![Segment { dead: Some(Buried { version: 7, imprint }), ..first }, second];
    let next = collection.turn().publish(Manifest { segments, ..old.manifest().clone() })?;
    assert_eq!((next.manifest().number, next.parts().len()), (2, 2));
    let parts: Vec<u32> = next.parts().iter().map(|part| part.dead.count()).collect();
    assert_eq!(parts, [1, 0]);
    assert!(Arc::ptr_eq(&old.parts().first().ok_or("part")?.opened, &next.parts().first().ok_or("part")?.opened));
    assert_eq!(rig.files.list(Path::new(FOLDER))?, ["MANIFEST-1", "MANIFEST-2", "catalog", "seg"]);
    assert_eq!(listed(&rig, "seg")?.len(), 6);
    drop(old);
    let again = collection.turn().publish(next.manifest().clone())?;
    assert!(Arc::ptr_eq(&again.parts().first().ok_or("part")?.dead, &next.parts().first().ok_or("part")?.dead));
    assert_eq!(rig.files.list(Path::new(FOLDER))?, ["MANIFEST-2", "MANIFEST-3", "catalog", "seg"]);
    drop((collection, next, again));
    let reopened = rig.collection()?;
    assert_eq!(rig.files.list(Path::new(FOLDER))?, ["MANIFEST-3", "catalog", "seg"]);
    assert_eq!(listed(&rig, "seg")?.len(), 5);
    let snapshot = reopened.snapshot();
    assert_eq!((snapshot.manifest().number, snapshot.parts().len(), snapshot.catalog().layers().len()), (3, 2, 1));
    assert_eq!(snapshot.parts().first().ok_or("part")?.dead.count(), 1);
    assert_eq!(reopened.fresh(), orphan + 1);
    Ok(())
}

#[test]
fn a_state_with_a_damaged_or_mismatched_file_is_refused() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let first = segment(&collection, &["alpha"])?;
    let published = collection.turn().publish(Manifest { segments: vec![first.clone()], ..Manifest::default() })?;
    let mismatched = RowSet::empty(first.rows + 1).encode();
    let files = collection.files();
    let placed = [
        files.place(&dead_name(first.id, 1), &packed(&[Tagged { tag: "rows", bytes: &mismatched }]))?,
        files.place(&dead_name(first.id, 2), &packed(&[Tagged { tag: "rows", bytes: &[9] }]))?,
        Imprint::default(),
    ];
    for (version, imprint) in (1..).zip(placed) {
        let segments = vec![Segment { dead: Some(Buried { version, imprint }), ..first.clone() }];
        let refused = collection.turn().publish(Manifest { segments, ..published.manifest().clone() });
        let path = Path::new(FOLDER).join(dead_name(first.id, version));
        let expected = if version == 3 { Failure::Missing(path) } else { Failure::Damaged(path) };
        assert_eq!(refused.err(), Some(expected), "version {version}");
    }
    assert_eq!(collection.snapshot().manifest().number, 1);
    let missing = vec![Segment { id: 99, rows: 1, ..Segment::default() }];
    let absent = lex_path(99);
    let refused = collection.turn().publish(Manifest { segments: missing, ..Manifest::default() });
    assert_eq!(refused.err(), Some(Failure::Missing(absent)));
    drop((collection, published));
    let lex = lex_path(first.id);
    let size = usize::try_from(rig.files.length(&lex)?)?;
    rig.files.faults.damage(&lex, size - 5);
    let opened = rig.collection()?.snapshot();
    assert_eq!(opened.damaged(), [Failure::Damaged(PathBuf::from(&lex))]);
    assert_eq!((opened.parts().len(), opened.manifest().segments.len(), opened.manifest().lacking), (0, 0, true));
    Ok(())
}

#[test]
fn a_store_of_another_format_is_refused_and_told_to_sync_anew() -> Tested {
    let rig = Rig::new();
    let folder = Path::new(FOLDER);
    let older = Manifest {
        number: 3,
        source: "notes".to_owned(),
        next: 9,
        format: FORMAT - 4,
        segments: vec![Segment { id: 1, rows: 4, ..Segment::default() }],
        ..Manifest::default()
    };
    publish(rig.files.as_ref(), folder, &older)?.settle()?;
    let refused = rig.collection().err();
    assert_eq!(
        refused,
        Some(Failure::Refused {
            path: folder.join(name(3)),
            reason: "the store is of another format: delete it and sync anew".to_owned(),
        })
    );
    assert_eq!(rig.files.list(folder)?, ["MANIFEST-3"]);
    Ok(())
}

#[test]
fn a_damaged_newest_manifest_is_passed_over_and_its_number_is_not_reused_after_a_publish_and_restart() -> Tested {
    let rig = Rig::new();
    let folder = Path::new(FOLDER);
    for number in 1..=3 {
        let manifest = Manifest { number, format: FORMAT, ..Manifest::default() };
        publish(rig.files.as_ref(), folder, &manifest)?.settle()?;
    }
    rig.files.faults.damage(&folder.join(name(3)), 3);
    let reopened = rig.collection()?;
    assert_eq!(reopened.snapshot().manifest().number, 2);
    assert_eq!(rig.files.list(folder)?, ["MANIFEST-2", "MANIFEST-3"]);
    let next = reopened.turn().publish(Manifest::default())?;
    assert_eq!(next.manifest().number, 4);
    assert_eq!(rig.files.list(folder)?, ["MANIFEST-4"]);
    drop((next, reopened));
    let restarted = Rig::over(Arc::new(rig.files.faults.restarted()));
    let again = restarted.collection()?;
    assert_eq!(again.snapshot().manifest().number, 4);
    assert_eq!(restarted.files.list(folder)?, ["MANIFEST-4"]);
    Ok(())
}

#[test]
fn a_store_of_another_format_is_refused_even_when_a_later_manifest_is_damaged() -> Tested {
    let rig = Rig::new();
    let folder = Path::new(FOLDER);
    let older = Manifest { number: 1, source: "notes".to_owned(), next: 9, format: FORMAT - 4, ..Manifest::default() };
    publish(rig.files.as_ref(), folder, &older)?.settle()?;
    publish(rig.files.as_ref(), folder, &Manifest { number: 2, format: FORMAT, ..Manifest::default() })?.settle()?;
    rig.files.faults.damage(&folder.join(name(2)), 3);
    let refused = rig.collection().err();
    assert_eq!(
        refused,
        Some(Failure::Refused {
            path: folder.join(name(1)),
            reason: "the store is of another format: delete it and sync anew".to_owned(),
        })
    );
    assert_eq!(rig.files.list(folder)?, ["MANIFEST-1", "MANIFEST-2"]);
    Ok(())
}

#[test]
fn a_manifest_at_the_largest_number_leaves_no_later_one() -> Tested {
    let rig = Rig::new();
    let folder = Path::new(FOLDER);
    publish(rig.files.as_ref(), folder, &Manifest { number: u64::MAX, format: FORMAT, ..Manifest::default() })?
        .settle()?;
    let collection = rig.collection()?;
    let refused = collection.turn().publish(Manifest::default());
    assert_eq!(
        refused.err().map(|failure| failure.to_string()),
        Some(format!(
            "{}: the manifest numbers have reached their end: start a new store",
            folder.join(name(u64::MAX)).display()
        ))
    );
    Ok(())
}

#[test]
fn files_placed_and_not_published_are_discarded_only_when_named() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (name, other) = (lex_name(40), lex_name(41));
    collection.files().place(&name, &raw(b"one"))?;
    collection.files().place(&other, &raw(b"two"))?;
    collection.files().discard(&[name.clone(), lex_name(99)])?;
    let left = listed(&rig, "seg")?;
    assert_eq!(left, [other.trim_start_matches("seg/")]);
    collection.files().discard(&[name])?;
    assert_eq!(listed(&rig, "seg")?, left);
    assert_eq!(collection.turn().snapshot().manifest(), collection.snapshot().manifest());
    collection.files().sweep()?;
    assert_eq!(listed(&rig, "seg")?, left);
    Ok(())
}

fn swap(rig: &Rig, kept: &Path, taken: &Path) -> Result<Vec<u8>, Failure> {
    let before = rig.io().whole(kept)?;
    rig.files.remove(kept)?;
    rig.files.write(kept, &rig.io().whole(taken)?)?;
    Ok(before)
}

fn restore(rig: &Rig, kept: &Path, before: &[u8]) -> Result<(), Failure> {
    rig.files.remove(kept)?;
    rig.files.write(kept, before)
}

#[test]
fn a_file_swapped_for_another_segments_or_gone_costs_only_its_segment() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (one, other) = (segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?);
    collection.turn().publish(Manifest { segments: vec![one.clone(), other.clone()], ..Manifest::default() })?;
    drop(collection);
    for path in [text_path, lex_path] {
        let (kept, taken) = (path(one.id), path(other.id));
        let before = swap(&rig, &kept, &taken)?;
        let swapped = rig.collection()?.snapshot();
        assert_eq!(swapped.damaged(), [Failure::Damaged(kept.clone())]);
        assert_eq!((swapped.manifest().segments.clone(), swapped.manifest().lacking), (vec![other.clone()], true));
        assert_eq!(swapped.parts().iter().map(|part| part.opened.id).collect::<Vec<u64>>(), [other.id]);
        rig.files.remove(&kept)?;
        let gone = rig.collection()?.snapshot();
        assert_eq!(gone.damaged(), [Failure::Missing(kept.clone())]);
        assert_eq!(gone.manifest().segments.as_slice(), std::slice::from_ref(&other));
        rig.files.write(&kept, &before)?;
    }
    let whole = rig.collection()?.snapshot();
    assert_eq!((whole.parts().len(), whole.damaged().len(), whole.manifest().lacking), (2, 0, false));
    Ok(())
}

#[test]
fn a_damaged_dead_rows_file_costs_its_segment_and_a_damaged_vector_file_only_itself() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let files = collection.files();
    let mut segments = vec![segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?];
    for (segment, value) in segments.iter_mut().zip([1.0_f32, -1.0]) {
        let mut dead = RowSet::empty(segment.rows);
        if value > 0.0 {
            dead.insert(0);
        }
        let rows = packed(&[Tagged { tag: "rows", bytes: &dead.encode() }]);
        let buried = files.place(&dead_name(segment.id, 5), &rows)?;
        segment.dead = Some(Buried { version: 5, imprint: buried });
        let attached = files.place(&vector_name(segment.id, 6), &vectored(0, 8, &[vec![value; 8]]))?;
        segment.parts.push(Attached { id: 6, first: 0, rows: 1, imprint: attached });
    }
    let [one, other] = segments.as_slice() else { return Err("two segments".into()) };
    let (one, other) = (one.clone(), other.clone());
    collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    drop(collection);
    let folder = Path::new(FOLDER);
    let (kept, taken) = (folder.join(dead_name(one.id, 5)), folder.join(dead_name(other.id, 5)));
    let before = swap(&rig, &kept, &taken)?;
    let without = rig.collection()?.snapshot();
    assert_eq!(without.damaged(), [Failure::Damaged(kept.clone())]);
    assert_eq!((without.manifest().segments.clone(), without.manifest().lacking), (vec![other.clone()], true));
    restore(&rig, &kept, &before)?;
    let (own, lent) = (folder.join(vector_name(one.id, 6)), folder.join(vector_name(other.id, 6)));
    let earlier = swap(&rig, &own, &lent)?;
    let bare = rig.collection()?.snapshot();
    assert_eq!(bare.damaged(), [Failure::Damaged(own.clone())]);
    let stripped = Segment { parts: Vec::new(), ..one.clone() };
    assert_eq!(bare.manifest().segments, [stripped, other.clone()]);
    assert!(!bare.manifest().lacking);
    let held: Vec<usize> = bare.parts().iter().map(|part| part.vectors.len()).collect();
    assert_eq!(held, [0, 1]);
    restore(&rig, &own, &earlier)?;
    let whole = rig.collection()?.snapshot();
    assert_eq!(
        (whole.parts().len(), whole.damaged().len(), whole.manifest().segments.clone()),
        (2, 0, vec![one, other])
    );
    Ok(())
}

#[test]
fn a_damaged_catalog_layer_leaves_the_segments_and_an_empty_catalog() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (first, published) = published(&collection)?;
    let counted = collection.turn().publish(Manifest { documents: 3, ..published.manifest().clone() })?;
    let layer = counted.manifest().catalogs.first().map(|layer| layer.id).ok_or("a layer")?;
    assert_eq!(counted.manifest().documents, 3);
    drop((collection, published, counted));
    let path = Path::new(FOLDER).join(catalog_name(layer));
    let size = usize::try_from(rig.files.length(&path)?)?;
    rig.files.faults.damage(&path, size.saturating_sub(5));
    let opened = rig.collection()?.snapshot();
    assert_eq!(opened.damaged(), [Failure::Damaged(path)]);
    assert_eq!((opened.manifest().segments.clone(), opened.parts().len()), (vec![first], 1));
    assert_eq!(
        (opened.manifest().catalogs.len(), opened.manifest().documents, opened.manifest().lacking),
        (0, 0, true)
    );
    assert_eq!(opened.catalog().layers().len(), 0);
    Ok(())
}

#[test]
fn a_read_that_runs_late_refuses_the_opening_instead_of_costing_a_segment() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let timing: Arc<dyn Clock> = Arc::<Ticking>::clone(&ticking);
    let rig = Rig::over(Arc::new(Memory::from(timing)));
    let collection = rig.collection()?;
    let first = segment(&collection, &["alpha"])?;
    collection.turn().publish(Manifest { segments: vec![first], ..Manifest::default() })?;
    drop(collection);
    ticking.tick(Duration::from_secs(3600));
    assert!(matches!(rig.collection().err(), Some(Failure::Late(_))));
    Ok(())
}

#[test]
fn a_manifest_that_names_a_file_by_another_length_or_checksum_is_refused() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let first = segment(&collection, &["alpha"])?;
    let published = collection.turn().publish(Manifest { segments: vec![first.clone()], ..Manifest::default() })?;
    let longer = Imprint { length: first.text.length.saturating_add(1), ..first.text };
    let other = Imprint { identity: first.lex.identity ^ 1, ..first.lex };
    let cases = [
        (Segment { text: longer, ..first.clone() }, text_path(first.id)),
        (Segment { lex: other, ..first.clone() }, lex_path(first.id)),
    ];
    for (segment, path) in cases {
        let refused = collection.turn().publish(Manifest { segments: vec![segment], ..published.manifest().clone() });
        assert_eq!(refused.err(), Some(Failure::Damaged(path)));
    }
    assert_eq!(collection.snapshot().manifest().number, 1);
    assert_eq!(
        (first.text.length, first.lex.length),
        (rig.files.length(&text_path(first.id))?, rig.files.length(&lex_path(first.id))?)
    );
    Ok(())
}
