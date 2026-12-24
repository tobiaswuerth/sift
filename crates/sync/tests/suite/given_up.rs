use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::vector_name;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::{Plan, Report, sync};
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::memory::refuse_a_read;
use sift_testkit::seeded::Seeded;

use crate::halfway::listed_in_time;
use crate::joining::assert_vectors;
use crate::recounted::{Told, told};
use crate::support::{plan, put, rows, run, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const LAST: &str = "zz.txt";
const OLD: &str = "an old ferry";

fn files_of_the_first_segment(kit: &Kit) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let id = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let own = kit.collection.folder().join(format!("seg/{id}."));
    let own = own.to_string_lossy().into_owned();
    Ok(kit.files.faults.paths().into_iter().filter(|path| path.to_string_lossy().starts_with(&own)).collect())
}

fn with_a_model(kit: &Kit) -> Result<Report, Failure> {
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    run(kit, Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) })
}

struct Losing {
    kit: Arc<Kit>,
    lost: Vec<PathBuf>,
}

impl Source for Losing {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.kit.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == LAST {
            listed_in_time(&self.kit.collection, "docs/d002.txt");
            for lost in &self.lost {
                self.kit.files.remove(lost).ok();
            }
        }
        self.kit.tree.read(path, from, most)
    }
}

#[test]
fn what_a_sync_added_before_it_met_a_lost_file_is_counted_as_added_by_that_sync() -> Tested {
    let kit = Arc::new(Kit::new()?);
    kit.tree.put("old.txt", OLD);
    kit.sync()?;
    let lost = files_of_the_first_segment(&kit)?;
    put(&kit, 0, 3);
    kit.tree.put(LAST, OLD);
    let losing = Losing { kit: Arc::clone(&kit), lost };
    let report = sync(&kit.pool, &kit.collection, Arc::new(losing), plan(1, EVERY))?;
    assert_eq!(told(&report), Told { added: 4, unchanged: 1, ..Told::default() });
    assert_eq!((report.passages, report.failures, report.lost.len()), (4, 0, 1));
    assert_eq!((kit.found("ferry")?.len(), kit.collection.snapshot().manifest().lacking), (4, false));
    Ok(())
}

#[test]
fn a_text_file_that_the_encoding_finds_damaged_is_given_up_and_what_it_held_is_read_again() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("old.txt", OLD);
    kit.sync()?;
    let texts =
        files_of_the_first_segment(&kit)?.into_iter().filter(|path| path.extension().is_some_and(|end| end == "text"));
    let texts: Vec<PathBuf> = texts.collect();
    assert_eq!(texts.len(), 1);
    for text in &texts {
        kit.files.faults.damage(text, 30);
    }
    put(&kit, 0, 4);
    let report = with_a_model(&kit)?;
    assert_eq!((report.meaning.as_deref(), report.encoded, report.lost.len()), (None, 5, 1));
    assert_eq!(told(&report), Told { added: 4, unchanged: 1, ..Told::default() });
    assert_eq!((kit.found("ferry")?.len(), kit.collection.snapshot().manifest().lacking), (5, false));
    assert_vectors(&kit)
}

#[test]
fn a_vector_file_that_the_encoding_finds_damaged_is_given_up_and_its_passages_are_encoded_again() -> Tested {
    let kit = Kit::new()?;
    let note = Seeded::new(11).note(4);
    kit.tree.put("note.md", &note);
    let held = with_a_model(&kit)?.encoded;
    let manifest = kit.collection.snapshot().manifest().clone();
    let first = manifest.segments.first().ok_or("a segment")?;
    let lost = kit.collection.folder().join(vector_name(first.id, first.parts.first().ok_or("a vector file")?.id));
    let length = usize::try_from(kit.files.length(&lost)?)?;
    (length / 2..length).step_by(7).for_each(|at| kit.files.faults.damage(&lost, at));
    kit.tree.put("copy.md", &format!("{note}\n\nA closing remark about the harbor.\n"));
    let report = with_a_model(&kit)?;
    assert_eq!((report.meaning.as_deref(), told(&report)), (None, Told { added: 1, unchanged: 1, ..Told::default() }));
    assert_eq!((report.encoded, vectors(&kit)), (u64::from(rows(&kit)), rows(&kit)));
    assert!(held > 1 && report.encoded > held);
    assert_vectors(&kit)
}

#[test]
fn a_text_file_that_cannot_be_read_for_once_ends_the_encoding_with_why_and_is_kept() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    kit.sync()?;
    refuse_a_read(&kit.files.faults, ".text");
    let report = with_a_model(&kit)?;
    assert!(report.meaning.as_ref().is_some_and(|why| why.ends_with("the fake files refused this read")), "{report:?}");
    assert_eq!((told(&report).unchanged, report.lost, vectors(&kit)), (3, Vec::new(), 0));
    let again = with_a_model(&kit)?;
    assert_eq!((again.meaning, again.encoded), (None, 3));
    assert_vectors(&kit)
}
