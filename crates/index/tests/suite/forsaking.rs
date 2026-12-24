use std::cell::Cell;
use std::path::Path;

use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_index::collection::{MOST_LOSSES, forsaken, retried};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Attached, Buried, Manifest, Segment, catalog_name, dead_name, vector_name};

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
    assert!(!forsaken(&collection, &accused, deadline), "a whole file is kept");
    assert!(!forsaken(&collection, &Failure::Damaged(text_path(99)), deadline), "no file of the store");
    assert!(!forsaken(&collection, &Failure::Late(text_path(one.id)), deadline), "no damage");
    assert_eq!((collection.snapshot().parts().len(), collection.turn().losses()), (2, 0));
    rig.files.faults.damage(&text_path(one.id), 30);
    assert!(forsaken(&collection, &accused, deadline));
    let now = collection.snapshot();
    assert_eq!(now.damaged(), std::slice::from_ref(&accused));
    assert_eq!(now.manifest().segments.as_slice(), std::slice::from_ref(&other));
    assert_eq!((now.manifest().lacking, now.parts().len(), collection.turn().losses()), (true, 1, 1));
    assert!(forsaken(&collection, &accused, deadline), "a file left out stays left out");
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
    assert!(forsaken(&collection, &Failure::Damaged(vectors.clone()), deadline));
    let bare = collection.snapshot();
    assert_eq!(bare.manifest().segments.as_slice(), std::slice::from_ref(&first));
    assert_eq!((bare.manifest().lacking, bare.parts().first().map(|part| part.vectors.len())), (false, Some(0)));
    let catalog = Path::new(FOLDER).join(catalog_name(layer));
    rig.files.remove(&catalog)?;
    assert!(forsaken(&collection, &Failure::Missing(catalog.clone()), deadline));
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
    assert!(forsaken(&collection, &Failure::Damaged(lost.clone()), rig.io().deadline));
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
    assert!(forsaken(&collection, &Failure::Damaged(lost.clone()), rig.io().deadline));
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
    assert!(forsaken(&collection, &accused, rig.io().deadline));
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
    assert!(forsaken(&collection, &Failure::Missing(dead.clone()), rig.io().deadline));
    let now = collection.snapshot();
    assert_eq!((now.manifest().segments.as_slice(), now.manifest().lacking), ([other].as_slice(), true));
    assert_eq!(now.damaged(), [Failure::Missing(dead)]);
    Ok(())
}

#[test]
fn a_reader_of_the_state_without_a_lost_file_keeps_its_files_over_a_later_publish() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (one, other) = (segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?);
    let (lost, kept) = (text_path(one.id), text_path(other.id));
    drop(collection.turn().publish(Manifest { segments: vec![one, other], ..Manifest::default() })?);
    rig.files.remove(&lost)?;
    assert!(forsaken(&collection, &Failure::Missing(lost), rig.io().deadline));
    let reading = collection.snapshot();
    drop(collection.turn().publish(Manifest::default())?);
    collection.files().sweep()?;
    assert!(rig.files.length(&kept).is_ok_and(|length| length > 0), "a reader still holds it");
    drop(reading);
    collection.files().sweep()?;
    assert_eq!(rig.files.length(&kept), Err(Failure::Missing(kept)));
    Ok(())
}
