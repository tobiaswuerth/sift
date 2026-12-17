use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_core::wire::{Damaged, Writer};
use sift_store::cache::Cache;
use sift_store::catalog::{self, Entry, State};
use sift_store::container::{Container, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{
    Attached, Manifest, Segment, catalog_name, dead_name, lex_name, name, text_name, vector_name,
};
use sift_store::publish::{newest, placed, publish, swept};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn memory() -> (Memory, Deadline) {
    let clock = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    (Memory::new(clock), deadline)
}

fn manifest(number: u64) -> Manifest {
    let segments = vec![
        Segment { id: 4, rows: 9, ..Segment::default() },
        Segment { id: 6, rows: 2, dead: Some(0), ..Segment::default() },
    ];
    Manifest { number, source: "notes".to_owned(), next: 12, encoder: None, segments, catalogs: vec![5, 7] }
}

#[test]
fn a_manifest_survives_its_encoding_and_names_its_files() -> Tested {
    let mut seeded = Seeded::new(3);
    for _ in 0..50 {
        let mut segments = Vec::new();
        for _ in 0..seeded.below(4) {
            let dead = (seeded.below(2) == 0).then_some(seeded.below(9));
            let rows = u32::try_from(seeded.below(1 << 30)).unwrap_or(0);
            let parts = (0..seeded.below(3))
                .map(|_| Attached {
                    id: seeded.draw(),
                    first: u32::try_from(seeded.below(1 << 30)).unwrap_or(0),
                    rows: u32::try_from(seeded.below(1 << 30)).unwrap_or(0),
                })
                .collect();
            segments.push(Segment { id: seeded.draw(), rows, dead, parts });
        }
        let mut catalogs = Vec::new();
        for _ in 0..seeded.below(3) {
            catalogs.push(seeded.draw());
        }
        let (number, next) = (seeded.draw(), seeded.draw());
        let encoder = (seeded.below(2) == 0).then(|| ContentHash::of(&seeded.draw().to_le_bytes()));
        let made = Manifest { number, source: seeded.words(3), next, encoder, segments, catalogs };
        assert_eq!(Manifest::decode(&made.encode())?, made);
    }
    let names =
        ["MANIFEST-3", "seg/4.text", "seg/4.lex", "seg/6.text", "seg/6.lex", "seg/6.dead-0", "catalog/5", "catalog/7"];
    assert_eq!(manifest(3).names(), names);
    assert_eq!(manifest(3).encoder, None);
    assert_eq!(Manifest::decode(&manifest(3).encode())?.encoder, None);
    assert_eq!((name(3), text_name(4), lex_name(4)), (names[0].to_owned(), names[1].to_owned(), names[2].to_owned()));
    assert_eq!((dead_name(6, 0), catalog_name(5)), (names[5].to_owned(), names[6].to_owned()));
    Ok(())
}

#[test]
fn the_vector_files_of_a_segment_are_named_with_its_other_files() -> Tested {
    let parts = vec![Attached { id: 8, first: 0, rows: 3 }, Attached { id: 11, first: 3, rows: 2 }];
    let held = Manifest {
        number: 2,
        encoder: Some(ContentHash::of(b"model")),
        segments: vec![Segment { id: 4, rows: 5, dead: None, parts }],
        ..Manifest::default()
    };
    assert_eq!(held.names(), ["MANIFEST-2", "seg/4.text", "seg/4.lex", "seg/4.vec-8", "seg/4.vec-11"]);
    assert_eq!(vector_name(4, 8), "seg/4.vec-8");
    assert_eq!(Manifest::decode(&held.encode())?, held);
    Ok(())
}

#[test]
fn a_manifest_cut_changed_or_padded_is_damaged() {
    let bytes = manifest(3).encode();
    for length in 0..bytes.len() {
        assert_eq!(Manifest::decode(bytes.get(..length).unwrap_or_default()), Err(Damaged), "length {length}");
    }
    for place in 0..bytes.len() {
        let mut changed = bytes.clone();
        if let Some(byte) = changed.get_mut(place) {
            *byte ^= 1;
        }
        assert_eq!(Manifest::decode(&changed), Err(Damaged), "byte {place}");
    }
    let mut body = bytes.get(..bytes.len() - 8).unwrap_or_default().to_vec();
    body.push(0);
    body.extend_from_slice(&sift_core::hash::checksum(&body).to_le_bytes());
    assert_eq!(Manifest::decode(&body), Err(Damaged));
}

#[test]
fn the_newest_whole_manifest_is_the_state() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let folder = Path::new("store");
    assert_eq!(newest(io, folder)?, Manifest::default());
    publish(&files, folder, &manifest(1))?;
    publish(&files, folder, &manifest(2))?;
    publish(&files, folder, &manifest(10))?;
    assert_eq!(newest(io, folder)?, manifest(10));
    assert_eq!(publish(&files, folder, &manifest(2)), Err(Failure::Exists(folder.join("MANIFEST-2"))));
    files.remove(&folder.join("tmp/MANIFEST-2"))?;
    files.damage(&folder.join("MANIFEST-10"), 3);
    assert_eq!(newest(io, folder)?, manifest(2));
    files.write(&folder.join("MANIFEST-11"), &manifest(1).encode())?;
    files.write(&folder.join("MANIFEST-x"), b"")?;
    assert_eq!(newest(io, folder)?, manifest(2));
    assert_eq!(files.list(&folder.join("tmp"))?, Vec::<String>::new());
    files.damage(&folder.join("MANIFEST-2"), 3);
    files.damage(&folder.join("MANIFEST-1"), 3);
    files.damage(&folder.join("absent"), 3);
    assert_eq!(newest(io, folder), Err(Failure::Damaged(folder.join("MANIFEST-11"))));
    assert_eq!(files.write(&folder.join("MANIFEST-1"), b""), Err(Failure::Exists(folder.join("MANIFEST-1"))));
    Ok(())
}

#[test]
fn a_placed_file_lands_under_its_name_and_a_sweep_removes_what_nothing_names() -> Tested {
    let (files, _) = memory();
    let folder = Path::new("store");
    placed(&files, folder, "seg/4.text", b"text")?;
    placed(&files, folder, "seg/9.text", b"orphan")?;
    placed(&files, folder, "catalog/5", b"rows")?;
    placed(&files, folder, "catalog/8", b"orphan")?;
    files.write(&folder.join("tmp/half"), b"")?;
    files.write(&folder.join("LOCK"), b"")?;
    publish(&files, folder, &manifest(1))?;
    publish(&files, folder, &manifest(2))?;
    let named: BTreeSet<String> = manifest(2).names().into_iter().collect();
    swept(&files, folder, &named, &["", "seg", "catalog"])?;
    let left = |files: &Memory| -> Vec<PathBuf> { files.paths() };
    let kept = ["LOCK", "MANIFEST-2", "catalog/5", "seg/4.text", "tmp/half"];
    assert_eq!(left(&files), kept.map(|name| folder.join(name)));
    swept(&files, folder, &named, &["tmp"])?;
    assert_eq!(left(&files).len(), 4);
    Ok(())
}

#[test]
fn a_crash_at_any_write_leaves_a_whole_state() -> Tested {
    let (files, deadline) = memory();
    let folder = Path::new("store");
    let state = |number: u64, id: u64| Manifest {
        number,
        encoder: None,
        source: String::new(),
        next: id + 1,
        segments: Vec::new(),
        catalogs: (1..=number).map(|step| step * 10).collect(),
    };
    let step = |files: &Memory, number: u64| -> Result<(), Failure> {
        placed(files, folder, &catalog_name(number * 10), &catalog::encode(&[]))?;
        publish(files, folder, &state(number, number * 10))
    };
    step(&files, 1)?;
    let before = files.changes();
    let probe = files.restarted();
    step(&probe, 2)?;
    let changes = probe.changes();
    assert_eq!((before, changes), (7, 7));
    for crash in 0..changes {
        let files = files.restarted();
        files.crash_at(crash);
        assert!(step(&files, 2).is_err(), "crash {crash}");
        assert!(files.list(folder).is_err());
        let after = files.restarted();
        let cache = Cache::new(0);
        let io = Io { files: &after, cache: &cache, deadline };
        let found = newest(io, folder)?;
        assert!(found == state(1, 10) || found == state(2, 20), "crash {crash}");
        assert!(catalog::read(io, folder, &found)?.is_empty(), "crash {crash}");
    }
    Ok(())
}

fn entries() -> Vec<Entry> {
    let content = Some(ContentHash::of(b"one"));
    vec![
        Entry { path: "a.md".to_owned(), state: State::Held { size: 3, changed: 9, content } },
        Entry { path: "b.jsonl".to_owned(), state: State::Held { size: 4, changed: 8, content: None } },
        Entry { path: "c.md".to_owned(), state: State::Failed { size: 5, changed: 7, reason: "too large".to_owned() } },
        Entry { path: "d.md".to_owned(), state: State::Gone },
    ]
}

#[test]
fn catalog_rows_survive_their_encoding_and_the_newest_row_wins() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let folder = Path::new("store");
    let rows = |bytes: &[u8]| -> Result<Vec<u8>, Failure> {
        let files = files.restarted();
        files.write(Path::new("rows"), bytes)?;
        let io = Io { files: &files, cache: &cache, deadline };
        Container::open(io, Path::new("rows"))?.whole(io, "rows")
    };
    assert_eq!(catalog::decode(&rows(&catalog::encode(&entries()))?)?, entries());
    let older = vec![Entry { path: "d.md".to_owned(), state: State::Held { size: 1, changed: 1, content: None } }];
    let newer = vec![
        Entry { path: "a.md".to_owned(), state: State::Gone },
        Entry { path: "0.md".to_owned(), state: State::Gone },
    ];
    placed(&files, folder, &catalog_name(1), &catalog::encode(&older))?;
    placed(&files, folder, &catalog_name(2), &catalog::encode(&entries()))?;
    placed(&files, folder, &catalog_name(3), &catalog::encode(&newer))?;
    let read = catalog::read(io, folder, &Manifest { catalogs: vec![1, 2, 3], ..Manifest::default() })?;
    assert_eq!(read.iter().map(|entry| entry.path.as_str()).collect::<Vec<_>>(), ["b.jsonl", "c.md"]);
    let merged = catalog::merged([entries(), older]);
    assert_eq!(merged.iter().map(|entry| entry.path.as_str()).collect::<Vec<_>>(), ["a.md", "b.jsonl", "c.md", "d.md"]);
    let stamps: Vec<_> = entries().iter().map(|entry| entry.state.stamp()).collect();
    assert_eq!(stamps, [Some((3, 9)), Some((4, 8)), Some((5, 7)), None]);
    let contents: Vec<_> = entries().iter().map(|entry| entry.state.content().copied()).collect();
    assert_eq!(contents, [Some(ContentHash::of(b"one")), None, None, None]);
    files.damage(&folder.join(catalog_name(2)), 12);
    let damaged = catalog::read(io, folder, &Manifest { catalogs: vec![2], ..Manifest::default() });
    assert_eq!(damaged, Err(Failure::Damaged(folder.join(catalog_name(2)))));
    Ok(())
}

#[test]
fn catalog_rows_cut_or_of_an_unknown_kind_are_damaged() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    files.write(Path::new("rows"), &catalog::encode(&entries()))?;
    let io = Io { files: &files, cache: &cache, deadline };
    let rows = Container::open(io, Path::new("rows"))?.whole(io, "rows")?;
    for length in 0..rows.len() {
        assert_eq!(catalog::decode(rows.get(..length).unwrap_or_default()), Err(Damaged), "length {length}");
    }
    let mut padded = rows.clone();
    padded.push(0);
    assert_eq!(catalog::decode(&padded), Err(Damaged));
    assert_eq!(catalog::decode(&[1, 1, b'x', 4, 0, 0]), Err(Damaged));
    files.write(Path::new("bad"), &packed(&[("rows", &[1, 1, b'x', 9])]))?;
    files.rename(Path::new("bad"), Path::new("store/catalog/4"))?;
    let read = catalog::read(io, Path::new("store"), &Manifest { catalogs: vec![4], ..Manifest::default() });
    assert_eq!(read, Err(Failure::Damaged(Path::new("store").join("catalog/4"))));
    Ok(())
}

#[test]
fn an_encoder_field_of_another_length_than_none_or_a_hash_is_damaged() {
    for length in [1, 5, 31, 33, 64] {
        let mut writer = Writer::default();
        writer.number(1);
        writer.text("notes");
        writer.number(2);
        writer.bytes(&vec![7; length]);
        writer.number(0);
        writer.number(0);
        let mut bytes = writer.finish();
        bytes.extend_from_slice(&sift_core::hash::checksum(&bytes).to_le_bytes());
        assert_eq!(Manifest::decode(&bytes), Err(Damaged), "length {length}");
    }
}
