use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_search::answer::{Learned, Offer, Request, Scope};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const VOCABULARY_READS: u64 = 1;

struct Faulting {
    inner: Arc<Memory>,
    lex_reads: Mutex<u32>,
}

impl Space for Faulting {}

impl Files for Faulting {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut left = locked(&self.lex_reads);
        let watching = path.to_string_lossy().ends_with(".lex") && *left > 0;
        if watching {
            *left = left.saturating_sub(1);
        }
        let refusing = watching && *left == 0;
        drop(left);
        if refusing {
            let reason = "the words leg was told to fail".to_owned();
            return Err(Failure::Refused { path: path.to_owned(), reason });
        }
        self.inner.read(path, from, length, deadline)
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

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

fn stocked() -> Result<(Kit, Arc<dyn Encoder>), Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry alpha");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    Ok((kit, encoder))
}

#[test]
fn a_word_search_whose_job_breaks_says_so_and_names_the_collection() -> Tested {
    let (kit, _) = stocked()?;
    kit.files.faults.unwind_on_read("0.lex", VOCABULARY_READS);
    let answer = kit.search("ferry", 100_000)?;
    assert_eq!(
        answer.partial.as_deref(),
        Some("kit was left out: the work broke off: the fake files broke on reading `0.lex`")
    );
    assert_eq!(answer.hits.len(), 0);
    Ok(())
}

#[test]
fn a_meaning_search_keeps_its_hits_when_the_words_job_breaks() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry alpha");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    let lexicon = kit
        .files
        .faults
        .paths()
        .into_iter()
        .find(|path| path.to_string_lossy().ends_with(".lex"))
        .ok_or("a lexicon file")?;
    let files = Arc::new(Faulting { inner: Arc::clone(&kit.files), lex_reads: Mutex::new(0) });
    let storage: Arc<dyn Files> = Arc::<Faulting>::clone(&files);
    let collection =
        Arc::new(Collection::open(storage, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone))?);
    *locked(&files.lex_reads) = 2;
    let scopes = vec![Scope { name: "kit".to_owned(), collection }];
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let learned = Learned { meaning: Offer::Ready(Arc::clone(&encoder)), ranking: Offer::Off };
    let answer = search(&kit.pool, &scopes, &Request::one("ferry", 100_000), deadline, &learned)?;
    let told = format!("kit was left out: {}: the words leg was told to fail", lexicon.display());
    assert_eq!(answer.partial.as_deref(), Some(told.as_str()));
    assert_eq!(answer.hits.len(), 1);
    Ok(())
}

#[test]
fn a_meaning_search_whose_job_breaks_says_so_and_names_the_collection() -> Tested {
    let (kit, encoder) = stocked()?;
    kit.files.faults.unwind_on_read(".vec", 0);
    let answer = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    assert_eq!(
        answer.partial.as_deref(),
        Some(
            "the meaning of kit is left out where it reads the work broke off: the fake files broke on reading `.vec`"
        )
    );
    assert_eq!(answer.hits.len(), 1);
    Ok(())
}

#[test]
fn a_phrase_check_whose_job_breaks_says_so_and_names_the_collection() -> Tested {
    let (kit, _) = stocked()?;
    kit.files.faults.unwind_on_read("0.text", 0);
    let answer = kit.search("\"ferry alpha\"", 100_000)?;
    assert_eq!(
        answer.partial.as_deref(),
        Some("kit was left out: the work broke off: the fake files broke on reading `0.text`")
    );
    assert_eq!(answer.hits.len(), 0);
    Ok(())
}
