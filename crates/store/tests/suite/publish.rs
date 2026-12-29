use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_core::wire::{Damaged, Writer};
use sift_store::cache::Cache;
use sift_store::catalog::Catalog;
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{
    Attached, Buried, Conversion, FORMAT, HeldLayer, Layered, Manifest, Segment, catalog_name, dead_name, lex_name,
    name, text_name, vector_name,
};
use sift_store::publish::{drafted, newest, place, publish, sweep};
use sift_testkit::catalogs::encoded;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::page_layers::drawn_totals;
use crate::rack::drawn_holds;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn memory() -> (Memory, Deadline) {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    (Memory::from(clock), deadline)
}

const fn layer(id: u64) -> Layered {
    Layered { id, imprint: Imprint { length: id.saturating_mul(100), identity: id.saturating_add(1) } }
}

const fn drawn(seeded: &mut Seeded) -> Imprint {
    Imprint { length: seeded.draw(), identity: seeded.draw() }
}

fn drawn_layers(seeded: &mut Seeded) -> Vec<Layered> {
    (0..seeded.below(3)).map(|_| Layered { id: seeded.draw(), imprint: drawn(seeded) }).collect()
}

fn manifest(number: u64) -> Manifest {
    let buried = Buried { version: 0, imprint: Imprint { length: 40, identity: 7 } };
    let segments = vec![
        Segment { id: 4, rows: 9, ..Segment::default() },
        Segment { id: 6, rows: 2, dead: Some(buried), ..Segment::default() },
    ];
    Manifest {
        number,
        source: "notes".to_owned(),
        next: 12,
        segments,
        catalogs: vec![layer(5), layer(7)],
        documents: 11,
        pages: vec![layer(9)],
        holds: vec![HeldLayer { layer: layer(10), standing: 2 }],
        format: FORMAT,
        ..Manifest::default()
    }
}

#[test]
fn a_manifest_survives_its_encoding_and_names_its_files() -> Tested {
    let mut seeded = Seeded::new(3);
    for _ in 0..50 {
        let mut segments = Vec::new();
        for _ in 0..seeded.below(4) {
            let dead = (seeded.below(2) == 0).then(|| Buried { version: seeded.below(9), imprint: drawn(&mut seeded) });
            let rows = u32::try_from(seeded.below(1 << 30)).unwrap_or(0);
            let mut parts = Vec::new();
            for _ in 0..seeded.below(3) {
                parts.push(Attached {
                    id: seeded.draw(),
                    first: u32::try_from(seeded.below(1 << 30)).unwrap_or(0),
                    rows: u32::try_from(seeded.below(1 << 30)).unwrap_or(0),
                    imprint: drawn(&mut seeded),
                });
            }
            let (text, lex) = (drawn(&mut seeded), drawn(&mut seeded));
            segments.push(Segment {
                id: seeded.draw(),
                rows,
                text,
                lex,
                dead,
                parts,
                rules: seeded.draw(),
                converts: vec![Conversion { name: seeded.words(1), version: seeded.draw() }],
            });
        }
        let (catalogs, pages, held) = (drawn_layers(&mut seeded), drawn_layers(&mut seeded), drawn_layers(&mut seeded));
        let holds = drawn_holds(&mut seeded, held);
        let (totals, documents, next) = (drawn_totals(&mut seeded), seeded.draw(), seeded.draw());
        let encoder = (seeded.below(2) == 0).then(|| ContentHash::of(&seeded.draw().to_le_bytes()));
        let (number, source, lacking) = (seeded.draw(), seeded.words(3), seeded.below(2) == 0);
        let kept = Manifest { catalogs, documents, pages, totals, format: FORMAT, lacking, ..Manifest::default() };
        let made = Manifest { number, source, next, encoder, segments, holds, listed: totals.unread, ..kept };
        assert_eq!(Manifest::decode(&made.encode())?, made);
    }
    let names =
        ["MANIFEST-3", "seg/4.text", "seg/4.lex", "seg/6.text", "seg/6.lex", "seg/6.dead-0", "catalog/5", "catalog/7"];
    assert_eq!(manifest(3).names(), [&names[..], &["pages/9", "held/10"]].concat());
    assert_eq!(manifest(3).encoder, None);
    assert_eq!(Manifest::decode(&manifest(3).encode())?.encoder, None);
    assert_eq!((name(3), text_name(4), lex_name(4)), (names[0].to_owned(), names[1].to_owned(), names[2].to_owned()));
    assert_eq!((dead_name(6, 0), catalog_name(5)), (names[5].to_owned(), names[6].to_owned()));
    Ok(())
}

#[test]
fn the_vector_files_of_a_segment_are_named_with_its_other_files() -> Tested {
    let imprint = Imprint { length: 64, identity: 5 };
    let parts = vec![Attached { id: 8, first: 0, rows: 3, imprint }, Attached { id: 11, first: 3, rows: 2, imprint }];
    let held = Manifest {
        number: 2,
        encoder: Some(ContentHash::of(b"model")),
        segments: vec![Segment { id: 4, rows: 5, parts, rules: 1, ..Segment::default() }],
        format: FORMAT,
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
    publish(&files, folder, &manifest(1))?.settle()?;
    publish(&files, folder, &manifest(2))?.settle()?;
    publish(&files, folder, &manifest(10))?.settle()?;
    assert_eq!(newest(io, folder)?, manifest(10));
    assert_eq!(publish(&files, folder, &manifest(2)).err(), Some(Failure::Exists(folder.join("MANIFEST-2"))));
    files.remove(&folder.join("tmp/MANIFEST-2"))?;
    files.faults.damage(&folder.join("MANIFEST-10"), 3);
    assert_eq!(newest(io, folder)?, manifest(2));
    files.write(&folder.join("MANIFEST-11"), &manifest(1).encode())?;
    files.write(&folder.join("MANIFEST-x"), b"")?;
    assert_eq!(newest(io, folder)?, manifest(2));
    assert_eq!(files.list(&folder.join("tmp"))?, Vec::<String>::new());
    files.faults.damage(&folder.join("MANIFEST-2"), 3);
    files.faults.damage(&folder.join("MANIFEST-1"), 3);
    files.faults.damage(&folder.join("absent"), 3);
    assert_eq!(newest(io, folder), Err(Failure::Damaged(folder.join("MANIFEST-11"))));
    assert_eq!(files.write(&folder.join("MANIFEST-1"), b""), Err(Failure::Exists(folder.join("MANIFEST-1"))));
    Ok(())
}

#[test]
fn a_placed_file_lands_under_its_name_and_a_sweep_removes_what_nothing_names() -> Tested {
    let (files, _) = memory();
    let folder = Path::new("store");
    place(&files, folder, "seg/4.text", b"text")?;
    place(&files, folder, "seg/9.text", b"orphan")?;
    place(&files, folder, "catalog/5", b"rows")?;
    place(&files, folder, "catalog/8", b"orphan")?;
    files.write(&folder.join("tmp/half"), b"")?;
    files.write(&folder.join("LOCK"), b"")?;
    publish(&files, folder, &manifest(1))?.settle()?;
    publish(&files, folder, &manifest(2))?.settle()?;
    let named: BTreeSet<String> = manifest(2).names().into_iter().collect();
    sweep(&files, folder, &named, &["", "seg", "catalog"])?;
    let left = |held: &Memory| -> Vec<PathBuf> { held.faults.paths() };
    let kept = ["LOCK", "MANIFEST-2", "catalog/5", "seg/4.text", "tmp/half"];
    assert_eq!(left(&files), kept.map(|name| folder.join(name)));
    sweep(&files, folder, &named, &["tmp"])?;
    assert_eq!(left(&files).len(), 4);
    Ok(())
}

const CRASHED: &str = "the process crashed";

fn cause<T>(result: Result<T, Failure>) -> Option<String> {
    result.err().and_then(|failure| failure.to_string().rsplit(": ").next().map(str::to_owned))
}

fn reopened(files: &Memory, deadline: Deadline, folder: &Path) -> Result<Manifest, Failure> {
    let cache = Cache::new(0);
    let io = Io { files, cache: &cache, deadline };
    let found = newest(io, folder)?;
    let opened = Catalog::open(io, folder, &found.catalogs, &Catalog::default())?;
    let mut rows = 0;
    opened.scan(io, "", &mut |_| {
        rows = usize::saturating_add(rows, 1);
        true
    })?;
    assert_eq!(rows, 0);
    Ok(found)
}

#[test]
fn a_crash_at_any_write_leaves_a_whole_state() -> Tested {
    let (files, deadline) = memory();
    files.faults.lose_unsettled_on_restart();
    let folder = Path::new("store");
    let empty = encoded(&[])?;
    let state = |number: u64, id: u64| Manifest {
        number,
        next: id.saturating_add(1),
        catalogs: (1..=number).map(|step| Layered { id: step.saturating_mul(10), imprint: empty.imprint }).collect(),
        documents: number,
        format: FORMAT,
        ..Manifest::default()
    };
    let step = |store: &Memory, number: u64| -> Result<(), Failure> {
        let id = number.saturating_mul(10);
        place(store, folder, &catalog_name(id), &empty.bytes)?;
        publish(store, folder, &state(number, id))?.settle()
    };
    step(&files, 1)?;
    let before = files.faults.changes();
    let probe = files.faults.restarted();
    step(&probe, 2)?;
    let changes = probe.faults.changes();
    assert_eq!((before, changes), (7, 7));
    for crash in 0..changes {
        let files = files.faults.restarted();
        files.faults.crash_at(crash);
        assert_eq!(cause(step(&files, 2)), Some(CRASHED.to_owned()), "crash {crash}");
        assert_eq!(cause(files.list(folder)), Some(CRASHED.to_owned()));
        let found = reopened(&files.faults.restarted(), deadline, folder)?;
        assert!(found == state(1, 10) || found == state(2, 20), "crash {crash}");
    }
    let done = files.faults.restarted();
    step(&done, 2)?;
    assert_eq!(reopened(&done.faults.restarted(), deadline, folder)?, state(2, 20));
    Ok(())
}

#[test]
fn an_encoder_field_of_another_length_than_none_or_a_hash_is_damaged() {
    for length in [1, 5, 31, 33, 64] {
        let mut writer = Writer::default();
        writer.byte(0);
        writer.number(FORMAT);
        writer.number(1);
        writer.text("notes");
        writer.number(2);
        writer.bytes(&vec![7; length]);
        writer.number(0);
        writer.number(0);
        writer.number(0);
        let mut bytes = writer.finish();
        bytes.extend_from_slice(&sift_core::hash::checksum(&bytes).to_le_bytes());
        assert_eq!(Manifest::decode(&bytes), Err(Damaged), "length {length}");
    }
}

#[test]
fn a_manifest_without_a_format_is_of_format_zero() -> Tested {
    let mut writer = Writer::default();
    writer.number(3);
    writer.text("notes");
    writer.number(12);
    writer.text("fields without a format");
    let mut older = writer.finish();
    older.extend_from_slice(&sift_core::hash::checksum(&older).to_le_bytes());
    let head = Manifest { number: 3, source: "notes".to_owned(), next: 12, ..Manifest::default() };
    assert_eq!((Manifest::decode(&older)?, head.format), (head, 0));
    Ok(())
}

#[test]
fn a_damaged_newest_manifest_is_passed_over_and_keeps_its_number_until_a_later_publish_sweeps_it() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let folder = Path::new("store");
    publish(&files, folder, &manifest(1))?.settle()?;
    publish(&files, folder, &manifest(2))?.settle()?;
    publish(&files, folder, &manifest(3))?.settle()?;
    files.faults.damage(&folder.join("MANIFEST-3"), 3);
    let opened = newest(io, folder)?;
    assert_eq!(opened, manifest(2));
    sweep(&files, folder, &opened.names().into_iter().collect(), &[""])?;
    assert_eq!(files.list(folder)?, ["MANIFEST-2", "MANIFEST-3"]);
    assert_eq!(publish(&files, folder, &manifest(3)).err(), Some(Failure::Exists(folder.join("MANIFEST-3"))));
    files.remove(&folder.join("tmp/MANIFEST-3"))?;
    publish(&files, folder, &manifest(4))?.settle()?;
    sweep(&files, folder, &manifest(4).names().into_iter().collect(), &[""])?;
    assert_eq!(files.list(folder)?, ["MANIFEST-4"]);
    let restarted = files.faults.restarted();
    let quiet = Cache::new(0);
    assert_eq!(newest(Io { files: &restarted, cache: &quiet, deadline }, folder)?, manifest(4));
    Ok(())
}

#[test]
fn names_that_are_not_a_manifest_number_are_not_manifests() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let folder = Path::new("store");
    for name in ["MANIFEST-x", "MANIFEST-1x", "MANIFEST-", "MANIFEST-99999999999999999999", "other"] {
        files.write(&folder.join(name), b"")?;
    }
    assert_eq!(newest(io, folder)?, Manifest::default());
    Ok(())
}

#[test]
fn a_name_that_publish_could_not_have_written_is_no_manifest_and_is_swept() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let folder = Path::new("store");
    publish(&files, folder, &manifest(1))?.settle()?;
    files.write(&folder.join("MANIFEST-18446744073709551616"), b"stray")?;
    files.write(&folder.join("MANIFEST-0002"), &manifest(2).encode())?;
    let opened = newest(io, folder)?;
    assert_eq!(opened, manifest(1));
    sweep(&files, folder, &opened.names().into_iter().collect(), &[""])?;
    assert_eq!(files.list(folder)?, ["MANIFEST-1"]);
    Ok(())
}

#[test]
fn a_manifest_of_another_format_is_read_as_far_as_its_head() -> Tested {
    for format in [FORMAT - 4, FORMAT - 1, FORMAT - 2, FORMAT - 3, FORMAT + 1, 0] {
        let other = Manifest { format, ..manifest(8) };
        let head = Manifest { number: 8, source: other.source.clone(), next: 12, format, ..Manifest::default() };
        assert_eq!(Manifest::decode(&other.encode())?, head, "format {format}");
    }
    assert_eq!(Manifest::decode(&manifest(8).encode())?, manifest(8));
    Ok(())
}

#[test]
fn a_manifest_says_whether_the_store_lacks_what_a_damaged_file_held() -> Tested {
    let whole = manifest(4);
    let lacking = Manifest { lacking: true, ..manifest(4) };
    assert_eq!(Manifest::decode(&lacking.encode())?, lacking);
    assert_ne!(lacking.encode(), whole.encode());
    let written = whole.encode();
    let body = written.get(..written.len().saturating_sub(9)).ok_or("a body")?;
    let mut earlier = body.to_vec();
    earlier.extend_from_slice(&sift_core::hash::checksum(body).to_le_bytes());
    assert_eq!(Manifest::decode(&earlier), Err(Damaged));
    Ok(())
}

#[test]
fn a_draft_waits_in_the_tmp_folder_under_its_flattened_name_until_it_is_promoted() -> Tested {
    let (files, _) = memory();
    let folder = Path::new("store");
    assert_eq!(drafted(folder, "seg/4.text"), Path::new("store/tmp/seg-4.text"));
    files.faults.refuse_at(1);
    let refused = Failure::Refused {
        path: drafted(folder, "seg/4.text"),
        reason: "the fake files refused this write".to_owned(),
    };
    assert_eq!(place(&files, folder, "seg/4.text", b"text"), Err(refused));
    assert_eq!(files.list(&folder.join("tmp"))?, ["seg-4.text"]);
    assert_eq!(files.list(&folder.join("seg"))?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_publish_after_one_that_was_refused_takes_the_same_number_and_replaces_its_draft() -> Tested {
    for step in 0..2 {
        let (files, deadline) = memory();
        let (folder, cache) = (Path::new("store"), Cache::new(0));
        files.faults.refuse_at(step);
        let refused = cause(publish(&files, folder, &manifest(1)));
        assert_eq!(refused.as_deref(), Some("the fake files refused this write"), "step {step}");
        assert_eq!(newest(Io { files: &files, cache: &cache, deadline }, folder)?, Manifest::default());
        publish(&files, folder, &manifest(1))?.settle()?;
        assert_eq!(newest(Io { files: &files, cache: &cache, deadline }, folder)?, manifest(1));
    }
    Ok(())
}
