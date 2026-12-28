use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::collection::forsaken;
use sift_index::scan::covered;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{text_name, vector_name};
use sift_sync::merge::due_join;
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::tree::Tree;

use crate::holding::roomed;
use crate::numberless::{blank_rows, named, put_void};
use crate::support::{put, rows, vectors};
use crate::withheld::{Amid, Lending, amid, leaked, lent_to, synced, unnamed};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const TWO_AT_ONCE: usize = 2;

fn put_long(kit: &Kit) {
    kit.tree.put("long.txt", &format!("{}void", "ferry cargo amber cedar granite\n".repeat(200)));
}

fn all_but_the_last(kit: &Kit) -> bool {
    let covered = vectors(kit) > 1 && vectors(kit).saturating_add(1) == rows(kit);
    covered && due_join(&kit.collection.snapshot(), &|_| false).is_none()
}

fn last_file(kit: &Kit) -> Option<PathBuf> {
    let snapshot = kit.collection.snapshot();
    let segment = snapshot.manifest().segments.first()?;
    Some(kit.collection.folder().join(vector_name(segment.id, segment.parts.last()?.id)))
}

fn lost(kit: &Kit, file: Option<PathBuf>) -> bool {
    file.is_some_and(|file| {
        kit.files.faults.damage(&file, 30);
        forsaken(&kit.collection, &Failure::Damaged(file), kit.collection.working().deadline)
    })
}

fn assert_no_gap(kit: &Kit) {
    for part in kit.collection.snapshot().parts() {
        let reached = part.vectors.iter().fold(0, |reached, file| {
            assert_eq!(file.first(), reached);
            covered(std::slice::from_ref(file))
        });
        assert_eq!(reached, part.opened.rows.count());
    }
}

#[test]
fn a_vector_file_lost_before_the_withheld_ones_of_its_segment_leaves_no_gap() -> Tested {
    let kit = Kit::new()?;
    put_long(&kit);
    let reached = || all_but_the_last(&kit) && !unnamed(&kit).is_empty();
    let losing = || lost(&kit, last_file(&kit));
    let Amid { ended, seen: lost } = amid(&kit, &Lending::whole(), reached, losing);
    let report = ended?;
    assert_eq!((lost, report.meaning, report.numberless), (true, None, 1));
    assert_no_gap(&kit);
    assert_eq!((vectors(&kit), blank_rows(&kit)?, leaked(&kit)?), (rows(&kit), 1, Vec::new()));
    Ok(())
}

#[test]
fn a_passage_left_out_is_still_named_when_a_file_lost_after_it_starts_the_sync_anew() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("long.txt", &format!("void{}", "\n\nferry cargo amber cedar granite".repeat(2_000)));
    let manner = Manner { pausing_bulk_at: Some(5), numberless: Some("void".to_owned()), ..Manner::default() };
    let fake = Arc::new(Fake::with("m", Manner { most_rows: Some(4), ..manner }));
    let encoder = roomed(&fake, TWO_AT_ONCE);
    let reached = || {
        let files = unnamed(&kit).len();
        if files == 1 {
            fake.resume();
        }
        files > 1
    };
    let damaging = || {
        let last = unnamed(&kit).into_iter().max_by_key(|path| (path.as_os_str().len(), path.clone()));
        last.inspect(|file| kit.files.faults.damage(file, 30)).is_some()
    };
    let Amid { ended, seen: damaged } = amid(&kit, &Lending::of(encoder), reached, damaging);
    let report = ended?;
    assert_eq!((damaged, kit.collection.turn().losses()), (true, 1));
    assert_eq!((report.meaning, report.numberless), (None, 1));
    assert_eq!(report.numberless_files, named(&["long.txt"]));
    assert_eq!((vectors(&kit), blank_rows(&kit)?, leaked(&kit)?), (rows(&kit), 1, Vec::new()));
    Ok(())
}

#[test]
fn a_vector_file_lost_while_its_segment_is_still_encoded_is_encoded_again() -> Tested {
    let kit = Kit::new()?;
    put_long(&kit);
    let manner = Manner { pausing_bulk_at: Some(1), numberless: Some("void".to_owned()), ..Manner::default() };
    let fake = Arc::new(Fake::with("m", manner));
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let lending = Lending::of(encoder);
    let Amid { ended, seen: lost } = std::thread::scope(|scope| {
        let running = scope.spawn(|| lent_to(&kit, &lending, Arc::<Tree>::clone(&kit.tree)));
        until(|| all_but_the_last(&kit));
        let seen = lost(&kit, last_file(&kit));
        fake.resume();
        Amid { ended: running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)), seen }
    });
    let report = ended?;
    assert_eq!((lost, report.meaning, report.numberless), (true, None, 1));
    assert_no_gap(&kit);
    assert_eq!((vectors(&kit), blank_rows(&kit)?, leaked(&kit)?), (rows(&kit), 1, Vec::new()));
    Ok(())
}

#[test]
fn a_sync_whose_folder_cannot_be_listed_leaves_no_passage_out() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    put_void(&kit, 1);
    kit.sync()?;
    kit.tree.refuse(&[""]);
    let refused = synced(&kit).err().map(|failure| failure.to_string());
    assert!(refused.as_ref().is_some_and(|said| said.contains("could not be listed")), "{refused:?}");
    assert_eq!((blank_rows(&kit)?, leaked(&kit)?), (0, Vec::new()));
    kit.tree.refuse(&[]);
    let report = synced(&kit)?;
    assert_eq!((report.meaning, report.numberless, blank_rows(&kit)?), (None, 1, 1));
    Ok(())
}

#[test]
fn a_file_the_encoding_finds_lost_is_given_up_though_the_sync_fails_for_another_reason_too() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    kit.sync()?;
    let segment = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let text = kit.collection.folder().join(text_name(segment));
    kit.files.remove(&text)?;
    kit.tree.refuse(&[""]);
    let refused = synced(&kit).err().map(|failure| failure.to_string());
    assert!(refused.as_ref().is_some_and(|said| said.contains("could not be listed")), "{refused:?}");
    assert_eq!(kit.collection.snapshot().damaged(), [Failure::Missing(text)]);
    kit.tree.refuse(&[]);
    let report = synced(&kit)?;
    assert_eq!((report.meaning, vectors(&kit), rows(&kit)), (None, 3, 3));
    Ok(())
}

#[test]
fn a_sync_that_only_encodes_leaves_the_passage_out_and_keeps_the_others() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    put_void(&kit, 1);
    kit.sync()?;
    let encoder: Arc<dyn Encoder> =
        Arc::new(Fake::with("m", Manner { numberless: Some("void".to_owned()), ..Manner::default() }));
    let report = encode(&kit, &encoder, EVERY)?;
    assert_eq!((report.meaning, report.encoded), (None, 4));
    assert_eq!((vectors(&kit), blank_rows(&kit)?, leaked(&kit)?), (4, 1, Vec::new()));
    Ok(())
}
