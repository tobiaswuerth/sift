use std::collections::BTreeSet;
use std::fmt::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_search::answer::{Answer, Learned, Request, Scope};
use sift_search::{search, search_counted};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::meaning::encode;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::buried::one_segment_of;
use crate::learned;
use crate::phrase_places::{recorded, records, written};

type Tested = Result<(), Box<dyn std::error::Error>>;

const FEW_FILLER_WORDS: u64 = 256;
const ANY_FILLER_WORD: u64 = u64::MAX;

struct Unreadable {
    file: PathBuf,
    within: Range<u64>,
}

struct TextsCounted {
    inner: Arc<Memory>,
    text_bytes: AtomicU64,
    text_files: Mutex<BTreeSet<PathBuf>>,
    reads_left: AtomicU64,
    unreadable: Option<Unreadable>,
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
        let lost = |held: &Unreadable| held.file == path && held.within.contains(&from);
        if before == 0 || self.unreadable.as_ref().is_some_and(lost) {
            return Err(Failure::Denied(path.to_owned()));
        }
        let bytes = self.inner.read(path, from, length, deadline)?;
        if path.to_string_lossy().ends_with(".text") {
            self.text_bytes.fetch_add(wide(bytes.len()), Ordering::SeqCst);
            locked(&self.text_files).insert(path.to_owned());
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
    text_files: BTreeSet<PathBuf>,
    reads: u64,
}

fn reading(kit: &Kit, query: &str, phrase_checks: u32, reads_left: u64) -> Result<Reading, Box<dyn std::error::Error>> {
    let files = Arc::new(TextsCounted {
        inner: Arc::clone(&kit.files),
        text_bytes: AtomicU64::new(0),
        text_files: Mutex::default(),
        reads_left: AtomicU64::new(u64::MAX),
        unreadable: None,
    });
    let storage: Arc<dyn Files> = Arc::<TextsCounted>::clone(&files);
    let store = Collection::open(storage, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone))?;
    let scopes = [Scope { name: NAME.to_owned(), collection: Arc::new(store) }];
    let request = Request { phrase_checks, ..Request::one(query, 1_000_000) };
    files.reads_left.store(reads_left, Ordering::SeqCst);
    locked(&files.text_files).clear();
    let answer = search(&kit.pool, &scopes, &request, &Learned::default())?;
    let reads = reads_left.wrapping_sub(files.reads_left.load(Ordering::SeqCst));
    let text_files = std::mem::take(&mut *locked(&files.text_files));
    Ok(Reading { answer, text_bytes: files.text_bytes.load(Ordering::SeqCst), text_files, reads })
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

pub(crate) fn segmented(segments: &[Vec<String>]) -> Result<Kit, Box<dyn std::error::Error>> {
    let (kit, mut numbers) = (Kit::new()?, 0_usize..);
    for (segment, texts) in segments.iter().enumerate() {
        let mut rows = String::new();
        for (text, number) in texts.iter().zip(&mut numbers) {
            let text = text.replace('\n', "\\n");
            writeln!(rows, "{{\"id\": \"r{number}\", \"text\": \"{text}\"}}")?;
        }
        kit.tree.put(&format!("part{segment}.jsonl"), &rows);
        one_segment_of(&kit, texts.len())?;
    }
    assert_eq!(kit.collection.snapshot().parts().len(), segments.len());
    Ok(kit)
}

fn noisy(random: &mut Seeded, words: &str, count: usize, vocabulary: u64) -> Vec<String> {
    let mut noise = || (0..90).map(|_| format!("w{:x}", random.below(vocabulary))).collect::<Vec<_>>().join(" ");
    (0..count).map(|_| format!("{words} {}", noise())).collect()
}

fn postings_read(kit: &Kit, query: &str, phrase_checks: u32) -> Result<u64, Box<dyn std::error::Error>> {
    let request = Request { phrase_checks, ..Request::one(query, 1_000_000) };
    Ok(search_counted(&kit.pool, &kit.scopes(), &request, &Learned::default())?.counts.postings)
}

#[test]
fn a_phrase_that_fills_the_answer_from_one_segment_costs_the_text_of_no_passage_of_the_others() -> Tested {
    let mut random = Seeded::new(780);
    let strong = noisy(&mut random, "alpha beta alpha beta alpha beta alpha beta", 220, FEW_FILLER_WORDS);
    let weak = noisy(&mut random, "alpha beta", 220, FEW_FILLER_WORDS);
    let other = noisy(&mut random, "alpha beta", 220, FEW_FILLER_WORDS);
    let kit = segmented(&[weak, strong, other])?;
    let words = reading(&kit, "alpha beta", 4_096, u64::MAX)?;
    let phrase = reading(&kit, "\"alpha beta\"", 4_096, u64::MAX)?;
    let found = records(&words.answer);
    assert_eq!((found.len(), found.iter().all(|number| (220..440).contains(number))), (200, true));
    assert_eq!((records(&phrase.answer), phrase.answer.partial), (found, None));
    assert_eq!((phrase.text_files.len(), phrase.text_files), (1, words.text_files));
    Ok(())
}

#[test]
fn passages_whose_places_promise_a_phrase_that_their_text_lacks_make_room_in_every_segment() -> Tested {
    let rest = " gale surf tide kelp".repeat(12);
    let row = |number: usize| {
        if number.is_multiple_of(9) { format!("foobar ba z{rest}") } else { "foo-\nbar ba-\nz".to_owned() }
    };
    let segments = [450, 450, 90].map(|count| (0..count).map(row).collect::<Vec<String>>());
    let holding = segments.iter().flatten().enumerate().filter(|(_, text)| written(text, "foobar ba z"));
    let holding: BTreeSet<usize> = holding.map(|(number, _)| number).collect();
    let kit = segmented(&segments)?;
    for checks in [0, 100, 4_096] {
        let answer = reading(&kit, "\"foobar ba z\"", checks, u64::MAX)?.answer;
        assert_eq!((records(&answer), answer.partial), (holding.clone(), None), "{checks}");
    }
    assert_eq!(holding.len(), 110);
    Ok(())
}

#[test]
fn a_pass_over_every_row_that_holds_the_words_decodes_each_list_once() -> Tested {
    let words = |number: usize| if number % 640 == 5 { "alpha beta" } else { "alpha x beta" };
    let texts: Vec<String> = (0..1_920).map(|number| format!("{} n{number}", words(number))).collect();
    let kit = recorded(&texts)?;
    let (lists, ranges_ranked_again) = (2 * 1_920, 2 * 3 * 128);
    assert_eq!(postings_read(&kit, "\"alpha beta\"", 0)?, lists + ranges_ranked_again);
    Ok(())
}

#[test]
fn a_rare_word_leads_its_phrase_through_the_list_of_a_common_word() -> Tested {
    let words = |number: usize| if number % 1_280 == 7 { "alpha beta" } else { "beta" };
    let texts: Vec<String> = (0..2_560).map(|number| format!("{} n{number}", words(number))).collect();
    let kit = recorded(&texts)?;
    let (rare, common_beside) = (2, 2 * 128);
    let (barring, ranking) = (rare + common_beside, rare + common_beside);
    assert_eq!(postings_read(&kit, "\"alpha beta\"", 4_096)?, barring + ranking);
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

#[test]
fn a_text_that_fails_to_read_after_others_of_its_segment_were_proven_takes_the_whole_segment_and_is_told() -> Tested {
    let mut random = Seeded::new(7_803);
    let strong = noisy(&mut random, "alpha beta alpha beta alpha beta", 60, ANY_FILLER_WORD);
    let failing = noisy(&mut random, "alpha beta alpha beta", 220, ANY_FILLER_WORD);
    let weak = noisy(&mut random, "alpha beta", 200, ANY_FILLER_WORD);
    let kit = segmented(&[strong, failing, weak])?;
    let mut held = kit.files.faults.paths();
    held.retain(|path| path.extension().is_some_and(|extension| extension == "text"));
    held.sort();
    let file = held.get(1).ok_or("the texts of the second segment")?.clone();
    let files = Arc::new(TextsCounted {
        inner: Arc::clone(&kit.files),
        text_bytes: AtomicU64::new(0),
        text_files: Mutex::default(),
        reads_left: AtomicU64::new(u64::MAX),
        unreadable: Some(Unreadable { file, within: 65_000..70_000 }),
    });
    let storage: Arc<dyn Files> = files;
    let store = Collection::open(storage, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone))?;
    let scopes = [Scope { name: NAME.to_owned(), collection: Arc::new(store) }];
    let request = Request::one("\"alpha beta\"", 1_000_000);
    let answer = search(&kit.pool, &scopes, &request, &Learned::default())?;
    let found = records(&answer);
    let of = |rows: Range<usize>| found.iter().filter(|number| rows.contains(number)).count();
    assert_eq!((found.len(), of(0..60), of(60..280)), (200, 60, 0));
    let told =
        "kit was searched in part, as sift may not read some of its store: see who may read the folder of the store";
    assert_eq!(answer.partial.as_deref(), Some(told));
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
