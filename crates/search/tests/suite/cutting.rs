use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_core::time::Deadline;
use sift_encode::{Encoder, Urgency, vectors};
use sift_index::cluster::{Clusters, Widths, grouped, rowed};
use sift_index::clustered::short;
use sift_index::collection::Collection;
use sift_index::probe::{ENTRIES, RANKED_LOT, RESCORED, chosen, guessed, leading, ranked};
use sift_index::scan::{Sought, rescored};
use sift_index::vectors::{Clustering, head};
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Hit, Request, Scope};
use sift_search::search;
use sift_store::container::{Grain, Imprint, Packer};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::memory::Memory;

use crate::clustering::{Plain, merge_but, refiled, sheet};
use crate::learned::ready;

const IN_PART: &str =
    "kit was searched in part, as some of its store could not be read: search again, and sync it if this stays";

type Tested = Result<(), Box<dyn std::error::Error>>;

const SHEETS: u32 = 33;
const SHEET_ROWS: u32 = 128;
const SIZE: usize = 100_000;
const TWINS: [[&str; 2]; 3] = [["automobile", "a2x7"], ["vessel", "a16x64"], ["feline", "a30x99"]];

fn a_cluster_for_each_row(plain: &Plain<'_>) -> Result<Imprint, Failure> {
    clustered_by_row(plain, &plain.codes)
}

pub(crate) fn clustered_by_row(plain: &Plain<'_>, estimated: &[u8]) -> Result<Imprint, Failure> {
    let Plain { collection, name, span, codes } = plain;
    let widths = Widths { width: at(span.width), short: at(short(*span)) };
    let rows: Vec<Clusters> =
        rowed(estimated, widths.width).into_iter().map(|row| grouped(vec![row], widths)).collect();
    let joined = |bytes: fn(&Clusters) -> &[u8]| rows.iter().flat_map(bytes).copied().collect();
    let sections: [(&str, Vec<u8>, Grain); 5] = [
        ("head", head(*span, Clustering { clusters: span.rows, short: short(*span) }), Grain::Coarse),
        ("starts", (0..=span.rows).flat_map(u32::to_le_bytes).collect(), Grain::Coarse),
        ("centres", joined(|clusters| &clusters.centres), Grain::Coarse),
        ("members", joined(|clusters| &clusters.members), Grain::Scattered),
        ("signs", joined(|clusters| &clusters.signs), Grain::Scattered),
    ];
    let mut packer = Packer::begin_in(collection.files().draft(name)?, "codes", Grain::Scattered)?;
    packer.write(codes)?;
    for (tag, bytes, grain) in &sections {
        packer.section_in(tag, *grain)?;
        packer.write(bytes)?;
    }
    packer.finish()
}

struct Field {
    kit: Kit,
    encoder: Arc<dyn Encoder>,
}

fn sown() -> Result<Field, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&TWINS)));
    for number in 0..SHEETS {
        kit.tree.put(&format!("a{number}.md"), &sheet(&format!("a{number}x"), SHEET_ROWS));
    }
    kit.sync()?;
    merge_but(&kit, &[])?;
    encode(&kit, &encoder, Duration::from_secs(60))?;
    Ok(Field { kit, encoder })
}

fn ranking_lots(kit: &Kit) -> Vec<usize> {
    let snapshot = kit.collection.snapshot();
    snapshot
        .parts()
        .iter()
        .flat_map(|part| part.vectors.iter())
        .map(|file| at(file.clustering().clusters).div_ceil(RANKED_LOT))
        .collect()
}

impl Field {
    fn answers(&self, pool: &Pool, collection: &Arc<Collection>) -> Result<Vec<Answer>, Box<dyn std::error::Error>> {
        let scopes = [Scope { name: "kit".to_owned(), collection: Arc::clone(collection) }];
        let answered = TWINS.iter().map(|[asked, _]| {
            let deadline = Deadline::within(self.kit.clock.as_ref(), Duration::from_secs(30));
            let answer = search(pool, &scopes, &Request::one(asked, SIZE), deadline, &ready(&self.encoder))?;
            Ok(Answer { steps: Vec::new(), ..answer })
        });
        answered.collect()
    }
}

const GATHERED: usize = 200;

fn named(passage: &str) -> Option<&str> {
    passage.split_whitespace().rfind(|word| *word != "---")
}

fn one_job_a_step(field: &Field, asked: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let ids = vec![field.encoder.tokens(asked, true)?];
    let query = vectors(field.encoder.as_ref(), ids, Urgency::Bulk)?.pop().ok_or("the question's vector")?;
    let (snapshot, io) = (field.kit.collection.snapshot(), field.kit.collection.bulk());
    let part = snapshot.parts().first().ok_or("a segment")?;
    let file = part.vectors.first().ok_or("its vectors")?;
    let ranking = ranked(io, file, &query, &(0..at(file.clustering().clusters)), ENTRIES)?;
    let sought = Sought { query: &query, keep: RESCORED, barred: &RowSet::empty(file.rows()) };
    let guesses = guessed(io, file, &sought, &chosen(&[&ranking], ENTRIES).concat(), &mut || false)?.found;
    let best = rescored(io, file, &query, &leading(&[&guesses], RESCORED).concat())?;
    let passages = part.opened.passages(io, &part.opened.rows.spans(io, 0..file.rows())?)?;
    let names = best.iter().take(GATHERED).filter_map(|near| named(passages.get(at(near.row))?));
    Ok(names.map(str::to_owned).collect())
}

fn in_rounds(hits: &[Hit], places: impl Fn(&Hit) -> BTreeSet<usize>) -> Vec<Option<usize>> {
    let mut met: BTreeMap<&str, usize> = BTreeMap::new();
    let mut nearest: Vec<&Hit> = hits.iter().collect();
    nearest.sort_by_key(|hit| places(hit).first().copied());
    nearest.sort_by_cached_key(|hit| {
        let round = met.entry(hit.at.split(':').next().unwrap_or_default()).or_default();
        *round = round.saturating_add(1);
        *round
    });
    nearest.into_iter().map(|hit| places(hit).first().copied()).collect()
}

#[test]
fn a_search_cut_into_lots_finds_what_one_job_a_step_finds_on_one_thread_and_on_eight() -> Tested {
    let field = sown()?;
    refiled(&field.kit, a_cluster_for_each_row)?;
    assert_eq!(ranking_lots(&field.kit), [2]);
    let answers = field.answers(&field.kit.pool, &field.kit.collection)?;
    for (answer, [asked, twin]) in answers.iter().zip(TWINS) {
        let best = one_job_a_step(&field, asked)?;
        let place = |word: &str| best.iter().position(|name| name == word);
        let places = |hit: &Hit| hit.text.split_whitespace().filter_map(place).collect::<BTreeSet<_>>();
        let found: BTreeSet<usize> = answer.hits.iter().flat_map(places).collect();
        assert_eq!(found, (0..GATHERED).collect(), "{asked}: the rows of one job");
        let first: Vec<Option<usize>> = answer.hits.iter().map(|hit| places(hit).first().copied()).collect();
        assert_eq!(first, in_rounds(&answer.hits, places), "{asked}: the order of one job");
        assert_eq!((best.first().map(String::as_str), answer.partial.as_deref()), (Some(twin), None));
    }
    for threads in [1, 8] {
        let pool = Pool::start(threads, Arc::clone(&field.kit.clock))?;
        assert_eq!(field.answers(&pool, &field.kit.collection)?, answers, "{threads} threads");
        pool.close()?;
    }
    Ok(())
}

struct Garbling {
    inner: Arc<Memory>,
    garbled: AtomicBool,
    proofs: AtomicU64,
}

impl Garbling {
    fn meant(&self, path: &Path) -> bool {
        path.to_string_lossy().contains(".vec") && self.garbled.load(Ordering::SeqCst)
    }
}

impl Space for Garbling {}

impl Files for Garbling {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        if self.meant(path) {
            self.garbled.store(false, Ordering::SeqCst);
        }
        let proving = path.to_string_lossy().contains(".vec");
        self.proofs.fetch_add(u64::from(proving), Ordering::SeqCst);
        self.inner.length(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut bytes = self.inner.read(path, from, length, deadline)?;
        if self.meant(path) {
            for byte in &mut bytes {
                *byte ^= 1;
            }
        }
        Ok(bytes)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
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

#[test]
fn a_file_that_many_lots_of_one_question_read_wrong_is_proven_once() -> Tested {
    let field = sown()?;
    refiled(&field.kit, a_cluster_for_each_row)?;
    let files = Arc::new(Garbling {
        inner: Arc::clone(&field.kit.files),
        garbled: AtomicBool::new(false),
        proofs: AtomicU64::new(0),
    });
    let storage: Arc<dyn Files> = Arc::<Garbling>::clone(&files);
    let collection =
        Arc::new(Collection::open(storage, Arc::clone(&field.kit.clock), &PathBuf::from("store"), Arc::new(Alone))?);
    let whole = field.answers(&field.kit.pool, &collection)?;
    let opened = files.proofs.load(Ordering::SeqCst);
    files.garbled.store(true, Ordering::SeqCst);
    let scopes = [Scope { name: "kit".to_owned(), collection: Arc::clone(&collection) }];
    let deadline = Deadline::within(field.kit.clock.as_ref(), Duration::from_secs(30));
    let hurt = search(&field.kit.pool, &scopes, &Request::one("automobile", SIZE), deadline, &ready(&field.encoder))?;
    assert_eq!(hurt.partial.as_deref(), Some(IN_PART));
    assert_eq!(files.proofs.load(Ordering::SeqCst) - opened, 1);
    assert_eq!(field.answers(&field.kit.pool, &collection)?, whole);
    Ok(())
}
