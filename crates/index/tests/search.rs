use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::markup::markdown;
use sift_core::passages::Policy;
use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::{Clock, Deadline};
use sift_index::best::{Found, Wanted, best};
use sift_index::collection::Collection;
use sift_index::lex::{Row, lexed};
use sift_index::lexicon::{Lexicon, Place};
use sift_index::segment::built;
use sift_index::snapshot::Snapshot;
use sift_store::cache::Cache;
use sift_store::catalog::{self, Entry, State};
use sift_store::container::packed;
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{Manifest, Segment, catalog_name, dead_name, lex_name, text_name};
use sift_sync::convert::drafted;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::reference::exhaustive;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn corpus(seeded: &mut Seeded, rows: u32) -> Vec<Row> {
    let mut made = Vec::new();
    for row in 0..rows {
        let mut terms: BTreeMap<String, u8> = BTreeMap::new();
        for _ in 0..=seeded.below(6) {
            terms.insert(seeded.word().to_owned(), u8::try_from(1 + seeded.below(255)).unwrap_or(1));
        }
        made.push(Row {
            place: Place { content: row / 3, first_line: 1, last_line: 1, ..Place::default() },
            terms: terms.into_iter().collect(),
        });
    }
    made
}

fn wanted(lexicon: &Lexicon, io: Io<'_>, words: &[&str]) -> Result<Vec<Wanted>, Failure> {
    let mut wanted = Vec::new();
    for word in words {
        if let Some(list) = lexicon.list(io, word)? {
            wanted.push(Wanted { list, rarity: rarity(u64::from(lexicon.rows()), u64::from(lexicon.held(word))) });
        }
    }
    Ok(wanted)
}

fn pairs(found: &[Found]) -> Vec<(u32, u64)> {
    found.iter().map(|found| (found.row, found.score.to_bits())).collect()
}

#[test]
fn the_best_rows_equal_scoring_every_row() -> Tested {
    let clock = Arc::new(Still::default());
    let files = Memory::new(clock.clone());
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline: Deadline::within(clock.as_ref(), Duration::from_secs(1)) };
    let mut seeded = Seeded::new(5);
    for round in 0..40 {
        let rows = u32::try_from(1 + seeded.below(700))?;
        let path = PathBuf::from(format!("{round}.lex"));
        files.write(&path, &lexed(corpus(&mut seeded, rows)))?;
        let lexicon = Lexicon::open(io, &path)?;
        let mut barred = RowSet::empty(rows);
        for _ in 0..seeded.below(40) {
            barred.insert(u32::try_from(seeded.below(u64::from(rows)))?);
        }
        for most in [0, 1, 3, 10, 1000] {
            let words: Vec<&str> = (0..=seeded.below(3)).map(|_| seeded.word()).collect();
            let wanted = wanted(&lexicon, io, &words)?;
            let found = best(&wanted, &barred, most, &mut || false);
            assert!(found.whole);
            assert_eq!(pairs(&found.found), pairs(&exhaustive(&wanted, &barred, most)), "round {round}, most {most}");
        }
    }
    Ok(())
}

#[test]
fn the_best_rows_are_found_without_scoring_every_range_and_a_late_search_says_so() -> Tested {
    let clock = Arc::new(Still::default());
    let files = Memory::new(clock.clone());
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline: Deadline::within(clock.as_ref(), Duration::from_secs(1)) };
    let row = |impact: u8| Row {
        place: Place { first_line: 1, last_line: 1, ..Place::default() },
        terms: vec![("amber".to_owned(), impact)],
    };
    let rows: Vec<Row> = (0..1280_u32).map(|number| row(if number / 128 == 7 { 200 } else { 10 })).collect();
    files.write(Path::new("one.lex"), &lexed(rows))?;
    let lexicon = Lexicon::open(io, Path::new("one.lex"))?;
    let wanted = wanted(&lexicon, io, &["amber", "absent"])?;
    let barred = RowSet::empty(1280);
    let mut scored = 0;
    let found = best(&wanted, &barred, 3, &mut || {
        scored += 1;
        false
    });
    assert_eq!(found.found.iter().map(|found| found.row).collect::<Vec<_>>(), [896, 897, 898]);
    assert_eq!((scored, found.whole), (1, true));
    let mut calls = 0;
    let late = best(&wanted, &barred, 500, &mut || {
        calls += 1;
        calls > 2
    });
    assert_eq!((late.found.len(), late.whole), (256, false));
    assert!(pairs(&late.found).iter().all(|pair| pairs(&exhaustive(&wanted, &barred, 2000)).contains(pair)));
    let tied = best(&wanted, &barred, 130, &mut || false);
    assert_eq!(
        tied.found.iter().map(|found| found.row).collect::<Vec<_>>(),
        (896..1024).chain(0..2).collect::<Vec<_>>()
    );
    Ok(())
}

struct Kit {
    files: Arc<Memory>,
    clock: Arc<Still>,
    folder: PathBuf,
}

impl Kit {
    fn new() -> Self {
        let clock = Arc::new(Still::default());
        Self { files: Arc::new(Memory::new(clock.clone())), clock, folder: PathBuf::from("store") }
    }

    fn open(&self) -> Result<Collection, Failure> {
        Collection::open(self.files.clone(), self.clock.clone(), &self.folder)
    }
}

fn segment(collection: &Collection, texts: &[&str]) -> Result<Segment, Failure> {
    let drafts =
        texts.iter().map(|text| drafted(ContentHash::of(text.as_bytes()), markdown(text), &[], Policy::STANDARD));
    let built = built(drafts.collect());
    let id = collection.fresh();
    collection.place(&text_name(id), &built.text)?;
    collection.place(&lex_name(id), &built.lex)?;
    Ok(Segment { id, rows: built.rows, ..Segment::default() })
}

fn held(path: &str, text: &str) -> Entry {
    let content = Some(ContentHash::of(text.as_bytes()));
    Entry { path: path.to_owned(), state: State::Held { size: 1, changed: 1, content } }
}

fn catalog() -> Vec<Entry> {
    vec![held("a.md", "# One\nalpha"), held("b.md", "# Two\nbeta"), held("copy.md", "# One\nalpha")]
}

fn published(collection: &Collection) -> Result<(Segment, Arc<Snapshot>), Failure> {
    let first = segment(collection, &["# One\nalpha", "# Two\nbeta"])?;
    let id = collection.fresh();
    collection.place(&catalog_name(id), &catalog::encode(&catalog()))?;
    let manifest = Manifest { segments: vec![first.clone()], catalogs: vec![id], ..Manifest::default() };
    Ok((first, collection.publish(manifest)?))
}

#[test]
fn a_published_state_is_what_a_reader_sees() -> Tested {
    let kit = Kit::new();
    let collection = kit.open()?;
    assert_eq!(collection.snapshot().manifest(), &Manifest::default());
    assert!(collection.snapshot().parts().is_empty() && collection.snapshot().catalog().layers().is_empty());
    let (_, old) = published(&collection)?;
    assert_eq!((old.manifest().number, old.manifest().next, old.parts().len()), (1, 2, 1));
    assert_eq!(old.place(&ContentHash::of(b"# Two\nbeta")), Some((0, 1)));
    assert_eq!(old.place(&ContentHash::of(b"absent")), None);
    let io = collection.patient();
    assert_eq!(old.catalog().holders(io, &ContentHash::of(b"# One\nalpha"), usize::MAX)?, ["a.md", "copy.md"]);
    assert_eq!(old.catalog().holders(io, &ContentHash::of(b"absent"), usize::MAX)?.len(), 0);
    let (found, absent) = (old.catalog().get(io, "b.md")?, old.catalog().get(io, "z.md")?);
    assert_eq!((found, absent), (Some(held("b.md", "# Two\nbeta")), None));
    assert_eq!(collection.clock().now(), kit.clock.as_ref().now());
    let lines = old.parts().first().ok_or("part")?.opened.texts.lines(collection.patient(), 0, 1, 2)?;
    assert_eq!(lines, ["# One", "alpha"]);
    Ok(())
}

#[test]
fn a_later_state_keeps_what_readers_hold_and_a_restart_sweeps_the_rest() -> Tested {
    let kit = Kit::new();
    let collection = kit.open()?;
    let (first, old) = published(&collection)?;
    let second = segment(&collection, &["gamma"])?;
    let mut dead = RowSet::empty(first.rows);
    dead.insert(1);
    let orphan = collection.fresh();
    collection.place(&lex_name(orphan), b"being written")?;
    collection.place(&dead_name(first.id, 7), &packed(&[("rows", &dead.encode())]))?;
    let segments = vec![Segment { dead: Some(7), ..first.clone() }, second];
    let next = collection.publish(Manifest { segments, ..old.manifest().clone() })?;
    assert_eq!((next.manifest().number, next.parts().len()), (2, 2));
    let parts: Vec<u32> = next.parts().iter().map(|part| part.dead.count()).collect();
    assert_eq!(parts, [1, 0]);
    assert!(Arc::ptr_eq(&old.parts().first().ok_or("part")?.opened, &next.parts().first().ok_or("part")?.opened));
    let names = |files: &Memory| files.list(&kit.folder).map(|root| (root, files.list(&kit.folder.join("seg"))));
    let (root, segments) = names(&kit.files)?;
    assert_eq!(root, ["MANIFEST-1", "MANIFEST-2", "catalog", "seg"]);
    assert_eq!(segments?.len(), 6);
    drop(old);
    let again = collection.publish(next.manifest().clone())?;
    assert!(Arc::ptr_eq(&again.parts().first().ok_or("part")?.dead, &next.parts().first().ok_or("part")?.dead));
    assert_eq!(kit.files.list(&kit.folder)?, ["MANIFEST-2", "MANIFEST-3", "catalog", "seg"]);
    drop((collection, next, again));
    let reopened = kit.open()?;
    assert_eq!(kit.files.list(&kit.folder)?, ["MANIFEST-3", "catalog", "seg"]);
    assert_eq!(kit.files.list(&kit.folder.join("seg"))?.len(), 5);
    let snapshot = reopened.snapshot();
    assert_eq!((snapshot.manifest().number, snapshot.parts().len(), snapshot.catalog().layers().len()), (3, 2, 1));
    assert_eq!(snapshot.parts().first().ok_or("part")?.dead.count(), 1);
    assert_eq!(reopened.fresh(), orphan + 1);
    Ok(())
}

#[test]
fn a_state_with_a_damaged_or_mismatched_file_is_refused() -> Tested {
    let kit = Kit::new();
    let collection = kit.open()?;
    let first = segment(&collection, &["alpha"])?;
    let published = collection.publish(Manifest { segments: vec![first.clone()], ..Manifest::default() })?;
    collection.place(&dead_name(first.id, 1), &packed(&[("rows", &RowSet::empty(first.rows + 1).encode())]))?;
    collection.place(&dead_name(first.id, 2), &packed(&[("rows", &[9])]))?;
    for version in [1, 2, 3] {
        let segments = vec![Segment { dead: Some(version), ..first.clone() }];
        let refused = collection.publish(Manifest { segments, ..published.manifest().clone() });
        assert!(refused.is_err(), "version {version}");
    }
    assert_eq!(collection.snapshot().manifest().number, 1);
    let missing = vec![Segment { id: 99, rows: 1, ..Segment::default() }];
    assert!(collection.publish(Manifest { segments: missing, ..Manifest::default() }).is_err());
    drop((collection, published));
    kit.files.damage(&kit.folder.join(lex_name(first.id)), 20);
    assert_eq!(kit.open().err(), Some(Failure::Damaged(kit.folder.join(lex_name(first.id)))));
    Ok(())
}

#[test]
fn hits_past_the_end_of_a_damaged_index_are_passed_over() -> Tested {
    let clock = Arc::new(Still::default());
    let files = Memory::new(clock.clone());
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline: Deadline::within(clock.as_ref(), Duration::from_secs(1)) };
    let sections: [(&str, &[u8]); 4] = [
        ("rows", &[1, 0, 1, 1, 0, 0]),
        ("terms", &[1, 1, b'a', 1, 6, 6]),
        ("heads", &[0, 1, 9, 5, 0, 9]),
        ("hits", &[0, 5, 200, 9, 3, 9]),
    ];
    files.write(Path::new("odd.lex"), &packed(&sections))?;
    let lexicon = Lexicon::open(io, Path::new("odd.lex"))?;
    let wanted = wanted(&lexicon, io, &["a"])?;
    let found = best(&wanted, &RowSet::empty(1), 10, &mut || false);
    assert_eq!(found.found.iter().map(|found| found.row).collect::<Vec<_>>(), [0]);
    assert!(found.whole);
    Ok(())
}
