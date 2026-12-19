use std::sync::Arc;

use sift_index::collection::Collection;
use sift_store::failure::Failure;
use sift_store::manifest::Manifest;
use sift_sync::merge::{Fold, folded, joins, merges};

use crate::rig::{Hook, Rig};
use crate::support::tag;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MERGED_TARGET: &str = ".lex";
const JOINED_TARGET: &str = ".vec-";

fn texts(from: usize, count: usize) -> Vec<String> {
    (from..).take(count).map(|number| format!("ferry {} cargo", tag(number))).collect()
}

fn put(rig: &Rig, from: usize, count: usize) {
    for (number, text) in (from..).zip(texts(from, count)) {
        rig.tree.put(&format!("docs/d{number:03}.txt"), &text);
    }
}

fn ids(collection: &Collection) -> Vec<u64> {
    collection.snapshot().parts().iter().map(|part| part.opened.id).collect()
}

fn amend(collection: &Arc<Collection>, change: impl FnOnce(&mut Manifest) + Send + 'static) -> Hook {
    let collection = Arc::clone(collection);
    Box::new(move || {
        let turn = collection.turn();
        let mut manifest = turn.snapshot().manifest().clone();
        change(&mut manifest);
        turn.publish(manifest).map(drop)
    })
}

fn seg_files(rig: &Rig) -> usize {
    let paths = rig.files.inner.faults.paths();
    paths
        .iter()
        .filter(|path| path.to_string_lossy().contains("seg/") && path.extension().is_some_and(|ext| ext == "lex"))
        .count()
}

#[test]
fn a_fold_over_a_segment_that_is_gone_publishes_nothing() -> Tested {
    let rig = Rig::new()?;
    put(&rig, 0, 20);
    rig.sync(10)?;
    let present = ids(&rig.collection);
    assert_eq!(present.len(), 2);
    assert!(!folded(&rig.collection, &Fold::Merge(vec![u64::MAX]), &|_| false)?);
    assert!(!folded(&rig.collection, &Fold::Merge(Vec::new()), &|_| false)?);
    assert!(!folded(&rig.collection, &Fold::Join { segment: u64::MAX, files: Vec::new() }, &|_| false)?);
    let first = present.first().copied().ok_or("a segment")?;
    assert!(!folded(&rig.collection, &Fold::Join { segment: first, files: vec![u64::MAX] }, &|_| false)?);
    assert_eq!(ids(&rig.collection), present);
    Ok(())
}

#[test]
fn a_fold_over_a_segment_that_is_held_is_dropped_with_its_files() -> Tested {
    let rig = Rig::new()?;
    put(&rig, 0, 20);
    rig.sync(10)?;
    let present = ids(&rig.collection);
    let before = seg_files(&rig);
    assert!(!folded(&rig.collection, &Fold::Merge(present.clone()), &|_| true)?);
    assert_eq!((ids(&rig.collection), seg_files(&rig)), (present, before));
    Ok(())
}

#[test]
fn a_deletion_published_while_two_segments_merge_is_kept_in_the_merged_one() -> Tested {
    let rig = Rig::new()?;
    put(&rig, 0, 20);
    rig.sync(10)?;
    let present = ids(&rig.collection);
    rig.tree.remove("docs/d000.txt");
    let nested = Arc::clone(&rig);
    rig.files.arm(MERGED_TARGET, 0, Box::new(move || nested.sync(10).map(drop)));
    assert!(folded(&rig.collection, &Fold::Merge(present), &|_| false)?);
    let snapshot = rig.collection.snapshot();
    let dead: Vec<u32> = snapshot.parts().iter().map(|part| part.dead.count()).collect();
    assert_eq!(dead, [1]);
    assert_eq!(snapshot.manifest().documents, 19);
    Ok(())
}

#[test]
fn a_merge_that_loses_the_race_to_another_publish_is_dropped_and_not_tried_again() -> Tested {
    let rig = Rig::new()?;
    for number in 0..8 {
        rig.craft(&texts(number, 1))?;
    }
    let hook = amend(&rig.collection, |manifest| drop(manifest.segments.remove(0)));
    rig.files.arm(MERGED_TARGET, 0, hook);
    assert_eq!(merges(&rig.collection)?, 0);
    assert_eq!(ids(&rig.collection).len(), 7);
    assert_eq!(seg_files(&rig), 8);
    Ok(())
}

#[test]
fn a_sync_whose_fold_loses_the_race_leaves_the_segments_as_they_are() -> Tested {
    let rig = Rig::new()?;
    put(&rig, 0, 24);
    let hook = amend(&rig.collection, |manifest| drop(manifest.segments.remove(0)));
    rig.files.arm(MERGED_TARGET, 16, hook);
    rig.sync(3)?;
    assert_eq!(ids(&rig.collection).len(), 7);
    assert_eq!(seg_files(&rig), 8);
    Ok(())
}

#[test]
fn files_of_vectors_scattered_over_a_partly_encoded_segment_are_joined() -> Tested {
    let rig = Rig::new()?;
    let id = rig.craft(&texts(0, 16))?;
    for first in 0..8 {
        rig.attach(id, first, 1)?;
    }
    joins(&rig.collection)?;
    let snapshot = rig.collection.snapshot();
    let held: Vec<(u32, u32)> =
        snapshot.parts().iter().flat_map(|part| part.vectors.iter().map(|file| (file.first(), file.rows()))).collect();
    assert_eq!(held, [(0, 8)]);
    Ok(())
}

#[test]
fn a_join_that_loses_the_race_to_another_publish_is_dropped() -> Tested {
    let rig = Rig::new()?;
    let id = rig.craft(&texts(0, 16))?;
    for first in 0..8 {
        rig.attach(id, first, 1)?;
    }
    let hook = amend(&rig.collection, |manifest| {
        for held in &mut manifest.segments {
            held.parts.truncate(held.parts.len().saturating_sub(1));
        }
    });
    rig.files.arm(JOINED_TARGET, 0, hook);
    joins(&rig.collection)?;
    let snapshot = rig.collection.snapshot();
    let files: usize = snapshot.parts().iter().map(|part| part.vectors.len()).sum();
    assert_eq!(files, 7);
    Ok(())
}

#[test]
fn vector_files_with_a_gap_between_them_are_left_alone() -> Tested {
    let rig = Rig::new()?;
    let id = rig.craft(&texts(0, 16))?;
    for first in [0, 1, 2, 3, 4, 5, 6, 8] {
        rig.attach(id, first, 1)?;
    }
    joins(&rig.collection)?;
    let snapshot = rig.collection.snapshot();
    let files: usize = snapshot.parts().iter().map(|part| part.vectors.len()).sum();
    assert_eq!(files, 8);
    Ok(())
}

#[test]
fn an_entry_whose_content_never_reached_a_segment_is_not_published() -> Tested {
    let rig = Rig::new()?;
    rig.tree.put("one.txt", "the same note");
    rig.tree.put("two.txt", "the same note");
    let path = std::path::PathBuf::from("store");
    rig.files.arm(".text", 0, Box::new(move || Err(Failure::Refused { path, reason: "the disk is full".to_owned() })));
    let failed = rig.sync(1).err().map(|failure| failure.to_string());
    assert_eq!(failed.as_deref(), Some("store: the disk is full"));
    assert_eq!(rig.collection.snapshot().manifest().documents, 0);
    Ok(())
}

#[test]
fn a_fold_names_the_segments_it_would_merge_or_join() {
    assert_eq!(Fold::Merge(vec![4, 7]).segments(), [4, 7]);
    assert_eq!(Fold::Join { segment: 9, files: vec![1, 2] }.segments(), [9]);
}

#[test]
fn a_merge_that_fails_leaves_its_segments_alone_for_the_rest_of_the_sync() -> Tested {
    let rig = Rig::new()?;
    put(&rig, 0, 27);
    let hook = amend(&rig.collection, |manifest| drop(manifest.segments.remove(0)));
    rig.files.arm(MERGED_TARGET, 18, hook);
    rig.sync(3)?;
    assert_eq!(ids(&rig.collection).len(), 8);
    Ok(())
}

#[test]
fn eight_segments_of_two_sizes_in_one_tier_merge_into_one() -> Tested {
    let rig = Rig::new()?;
    for number in 0..4 {
        rig.craft(&texts(number, 1))?;
        rig.craft(&texts(number.saturating_add(10), 3))?;
    }
    assert_eq!(merges(&rig.collection)?, 1);
    assert_eq!(ids(&rig.collection).len(), 1);
    Ok(())
}

#[test]
fn two_vector_files_covering_a_whole_segment_are_joined() -> Tested {
    let rig = Rig::new()?;
    let id = rig.craft(&texts(0, 16))?;
    rig.attach(id, 0, 8)?;
    rig.attach(id, 8, 8)?;
    joins(&rig.collection)?;
    let snapshot = rig.collection.snapshot();
    let held: Vec<(u32, u32)> =
        snapshot.parts().iter().flat_map(|part| part.vectors.iter().map(|file| (file.first(), file.rows()))).collect();
    assert_eq!(held, [(0, 16)]);
    Ok(())
}

#[test]
fn eight_scattered_vector_files_of_two_sizes_in_one_tier_are_joined() -> Tested {
    let rig = Rig::new()?;
    let id = rig.craft(&texts(0, 20))?;
    for (first, rows) in [(0, 1), (1, 1), (2, 1), (3, 1), (4, 3), (7, 3), (10, 3), (13, 3)] {
        rig.attach(id, first, rows)?;
    }
    joins(&rig.collection)?;
    let snapshot = rig.collection.snapshot();
    let held: Vec<(u32, u32)> =
        snapshot.parts().iter().flat_map(|part| part.vectors.iter().map(|file| (file.first(), file.rows()))).collect();
    assert_eq!(held, [(0, 16)]);
    Ok(())
}

#[test]
fn a_merge_without_deletions_records_no_dead_rows() -> Tested {
    let rig = Rig::new()?;
    for number in 0..8 {
        rig.craft(&texts(number, 1))?;
    }
    assert_eq!(merges(&rig.collection)?, 1);
    let manifest = rig.collection.snapshot().manifest().clone();
    assert_eq!(
        (manifest.segments.len(), manifest.segments.first().map(|segment| segment.dead.is_none())),
        (1, Some(true))
    );
    Ok(())
}

#[test]
fn a_merge_dropped_when_a_dead_row_is_revived_meanwhile_leaves_the_segments_as_they_are() -> Tested {
    let rig = Rig::new()?;
    put(&rig, 0, 70);
    rig.sync(10)?;
    rig.tree.remove("docs/d000.txt");
    rig.sync(10)?;
    rig.craft(&texts(70, 8))?;
    let hook = amend(&rig.collection, |manifest| {
        for segment in &mut manifest.segments {
            if segment.dead.is_some() {
                segment.dead = None;
            }
        }
    });
    rig.files.arm(MERGED_TARGET, 0, hook);
    assert_eq!(merges(&rig.collection)?, 0);
    assert_eq!(ids(&rig.collection).len(), 8);
    Ok(())
}
