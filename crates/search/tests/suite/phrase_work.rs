use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_search::answer::{Answer, Learned, Request, Scope};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::meaning::encode;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::learned;
use crate::phrase_places::{recorded, records};

type Tested = Result<(), Box<dyn std::error::Error>>;

struct TextsCounted {
    inner: Arc<Memory>,
    text_bytes: AtomicU64,
    reads_left: AtomicU64,
}

impl Space for TextsCounted {}

impl Files for TextsCounted {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let before = self.reads_left.fetch_sub(1, Ordering::SeqCst);
        if before == 0 {
            return Err(Failure::Denied(path.to_owned()));
        }
        let bytes = self.inner.read(path, from, length, deadline)?;
        if path.to_string_lossy().ends_with(".text") {
            self.text_bytes.fetch_add(wide(bytes.len()), Ordering::SeqCst);
        }
        Ok(bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

struct Reading {
    answer: Answer,
    text_bytes: u64,
    reads: u64,
}

fn reading(kit: &Kit, query: &str, phrase_checks: u32, reads_left: u64) -> Result<Reading, Box<dyn std::error::Error>> {
    let files = Arc::new(TextsCounted {
        inner: Arc::clone(&kit.files),
        text_bytes: AtomicU64::new(0),
        reads_left: AtomicU64::new(u64::MAX),
    });
    let storage: Arc<dyn Files> = Arc::<TextsCounted>::clone(&files);
    let store = Collection::open(storage, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone))?;
    let scopes = [Scope { name: NAME.to_owned(), collection: Arc::new(store) }];
    let request = Request { phrase_checks, ..Request::one(query, 1_000_000) };
    files.reads_left.store(reads_left, Ordering::SeqCst);
    let answer = search(&kit.pool, &scopes, &request, &Learned::default())?;
    let reads = reads_left.wrapping_sub(files.reads_left.load(Ordering::SeqCst));
    Ok(Reading { answer, text_bytes: files.text_bytes.load(Ordering::SeqCst), reads })
}

#[test]
fn two_words_that_stand_together_in_three_passages_cost_the_text_of_no_other_passage() -> Tested {
    let together = [0, 200, 399];
    let mut random = Seeded::new(80);
    let texts: Vec<String> = (0..400)
        .map(|number| {
            let words = if together.contains(&number) { "marker alpha beta" } else { "alpha x beta alpha" };
            let noise: Vec<String> = (0..90).map(|_| format!("w{:x}", random.below(u64::MAX))).collect();
            format!("{words} {}", noise.join(" "))
        })
        .collect();
    let kit = recorded(&texts)?;
    for checks in [8, 4_096] {
        let marked = reading(&kit, "marker", checks, u64::MAX)?;
        let phrase = reading(&kit, "\"alpha beta\"", checks, u64::MAX)?;
        assert_eq!((records(&phrase.answer), records(&marked.answer)), (together.into(), together.into()), "{checks}");
        assert_eq!((phrase.answer.partial, phrase.text_bytes), (None, marked.text_bytes), "{checks}");
        let either = reading(&kit, "\"alpha beta\" OR \"beta zebra\"", checks, u64::MAX)?;
        assert_eq!((records(&either.answer), either.text_bytes), (together.into(), marked.text_bytes), "{checks}");
    }
    Ok(())
}

#[test]
fn a_read_that_fails_at_any_point_of_a_quoted_search_is_told_and_never_adds_a_passage() -> Tested {
    let texts: Vec<String> = (0..200)
        .map(|number| if number % 90 == 0 { format!("alpha beta n{number}") } else { format!("beta alpha n{number}") })
        .collect();
    let kit = recorded(&texts)?;
    let whole = reading(&kit, "\"alpha beta\"", 0, u64::MAX)?;
    assert_eq!(records(&whole.answer), [0, 90, 180].into());
    let mut told = 0;
    for left in 0..whole.reads {
        let answer = reading(&kit, "\"alpha beta\"", 0, left)?.answer;
        let found = records(&answer);
        let expected = records(&whole.answer);
        let sound = found == expected || (found.is_subset(&expected) && answer.partial.is_some());
        assert!(sound, "after {left} reads: {found:?}, {:?}", answer.partial);
        told += usize::from(answer.partial.is_some());
    }
    assert!(told > 0, "no read failed");
    Ok(())
}

const EVERY: Duration = Duration::from_secs(60);

fn built(texts: &[String]) -> Result<(Kit, Arc<dyn Encoder>), Box<dyn std::error::Error>> {
    let kit = recorded(texts)?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    encode(&kit, &encoder, EVERY)?;
    Ok((kit, encoder))
}

fn meant(kit: &Kit, encoder: &Arc<dyn Encoder>, phrase_checks: u32) -> Result<Answer, Box<dyn std::error::Error>> {
    let request = Request { phrase_checks, ..Request::one("\"red boat\"", 1_000_000) };
    Ok(search(&kit.pool, &kit.scopes(), &request, &learned::ready(encoder))?)
}

#[test]
fn meaning_searches_only_the_passages_where_the_quoted_words_stand_together_once_every_row_was_read() -> Tested {
    let strong = (0..220).map(|number| format!("red boat red boat red boat gale surf tide kelp n{number}"));
    let near = std::iter::once("red boat ferry".to_owned());
    let apart = (0..260).map(|_| "boat red".to_owned());
    let texts: Vec<String> = strong.chain(near).chain(apart).collect();
    let (kit, encoder) = built(&texts)?;
    let answer = meant(&kit, &encoder, 0)?;
    let found = records(&answer);
    assert!(found.contains(&220), "the passage near by meaning alone is missing");
    assert!(found.iter().all(|number| *number <= 220), "{found:?}");
    assert_eq!((found.len(), answer.partial), (200, None));
    Ok(())
}

#[test]
fn meaning_and_words_answer_a_quoted_text_with_the_passages_that_hold_it_after_every_row_was_read() -> Tested {
    let holding = (0..40).map(|number| format!("red boat n{number}"));
    let failing = (0..230).map(|number| format!("boat red n{number}"));
    let texts: Vec<String> = holding.chain(failing).collect();
    let (kit, encoder) = built(&texts)?;
    for checks in [0, 4_096] {
        let answer = meant(&kit, &encoder, checks)?;
        assert_eq!((records(&answer), answer.partial), ((0..40).collect(), None), "{checks}");
    }
    Ok(())
}
