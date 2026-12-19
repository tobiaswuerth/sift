use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::rows::RowSet;
use sift_core::time::Clock;
use sift_index::collection::Collection;
use sift_index::snapshot::{Seat, Snapshot};
use sift_store::catalog::{Entry, State, encode};
use sift_store::container::{Imprint, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{
    Attached, Buried, FORMAT, Layered, Manifest, Segment, catalog_name, dead_name, lex_name, vector_name,
};
use sift_store::publish::publish;

use crate::rig::{FOLDER, Rig, Tested, lex_path, raw, segment, text_path};
use crate::vectors::vectored;

fn held(path: &str, text: &str) -> Entry {
    let content = Some(ContentHash::of(text.as_bytes()));
    Entry { path: path.to_owned(), state: State::Held { size: 1, changed: 1, content } }
}

fn catalog() -> Vec<Entry> {
    vec![held("a.md", "# One\nalpha"), held("b.md", "# Two\nbeta"), held("copy.md", "# One\nalpha")]
}

fn published(collection: &Collection) -> Result<(Segment, Arc<Snapshot>), Box<dyn std::error::Error>> {
    let first = segment(collection, &["# One\nalpha", "# Two\nbeta"])?;
    let id = collection.fresh();
    let imprint = collection.files().place(&catalog_name(id), &encode(&catalog()))?;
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
    let io = collection.patient();
    assert_eq!(old.place(io, &ContentHash::of(b"# Two\nbeta"))?, Some(Seat { part: 0, content: 1 }));
    assert_eq!(old.place(io, &ContentHash::of(b"absent"))?, None);
    assert_eq!(old.places(io, &ContentHash::of(b"# Two\nbeta"))?, [Seat { part: 0, content: 1 }]);
    assert_eq!(old.catalog().holders(io, &ContentHash::of(b"# One\nalpha"), usize::MAX)?, ["a.md", "copy.md"]);
    assert_eq!(old.catalog().holders(io, &ContentHash::of(b"absent"), usize::MAX)?.len(), 0);
    let (found, absent) = (old.catalog().get(io, "b.md")?, old.catalog().get(io, "z.md")?);
    assert_eq!((found, absent), (Some(held("b.md", "# Two\nbeta")), None));
    assert_eq!(collection.clock().now(), rig.clock.now());
    assert_eq!(collection.folder(), Path::new(FOLDER));
    assert_eq!(collection.bulk().deadline.left(rig.clock.as_ref()).as_secs(), 24 * 3600);
    Ok(())
}

#[test]
fn the_passages_of_a_published_segment_are_read_back_under_their_headings() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (_, old) = published(&collection)?;
    let io = collection.patient();
    let part = old.parts().first().ok_or("part")?;
    assert_eq!(part.opened.texts.lines(io, 0, 1, 2)?, ["# One", "alpha"]);
    let places = part.opened.rows.places(io, 0..part.opened.rows.count())?;
    let passages = part.opened.passages(io, &places)?;
    assert_eq!(passages.len(), places.len());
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
    rig.files.damage(&lex, size - 5);
    assert_eq!(rig.collection().err(), Some(Failure::Damaged(PathBuf::from(&lex))));
    Ok(())
}

#[test]
fn a_manifest_of_an_older_format_is_opened_as_an_empty_state_that_keeps_the_source() -> Tested {
    let rig = Rig::new();
    let older = Manifest {
        number: 3,
        source: "notes".to_owned(),
        next: 9,
        format: FORMAT - 1,
        segments: vec![Segment { id: 1, rows: 4, ..Segment::default() }],
        ..Manifest::default()
    };
    publish(rig.files.as_ref(), Path::new(FOLDER), &older)?;
    let collection = rig.collection()?;
    let now = collection.snapshot();
    assert_eq!((now.manifest().number, now.manifest().format, now.manifest().next), (4, FORMAT, 9));
    assert_eq!(now.manifest().source, "notes");
    assert!(now.parts().is_empty());
    assert_eq!(collection.fresh(), 9);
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

#[test]
fn a_file_swapped_for_another_segments_file_of_its_kind_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (one, other) = (segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?);
    collection.turn().publish(Manifest { segments: vec![one.clone(), other.clone()], ..Manifest::default() })?;
    drop(collection);
    for path in [text_path, lex_path] {
        let (kept, taken) = (path(one.id), path(other.id));
        let before = rig.io().whole(&kept)?;
        rig.files.remove(&kept)?;
        rig.files.write(&kept, &rig.io().whole(&taken)?)?;
        assert_eq!(rig.collection().err(), Some(Failure::Damaged(kept.clone())));
        rig.files.remove(&kept)?;
        rig.files.write(&kept, &before)?;
    }
    assert_eq!(rig.collection()?.snapshot().parts().len(), 2);
    Ok(())
}

#[test]
fn a_vector_or_dead_rows_file_swapped_for_another_segments_is_refused_as_damaged() -> Tested {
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
    let ids: Vec<u64> = segments.iter().map(|segment| segment.id).collect();
    collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    drop(collection);
    let [one, other] = ids.as_slice() else { return Err("two segments".into()) };
    let folder = Path::new(FOLDER);
    for name in [|id: u64| dead_name(id, 5), |id: u64| vector_name(id, 6)] {
        let (kept, taken) = (folder.join(name(*one)), folder.join(name(*other)));
        let before = rig.io().whole(&kept)?;
        rig.files.remove(&kept)?;
        rig.files.write(&kept, &rig.io().whole(&taken)?)?;
        assert_eq!(rig.collection().err(), Some(Failure::Damaged(kept.clone())));
        rig.files.remove(&kept)?;
        rig.files.write(&kept, &before)?;
    }
    assert_eq!(rig.collection()?.snapshot().parts().len(), 2);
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
