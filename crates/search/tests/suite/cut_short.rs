use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::help::Alone;
use sift_core::markup::plain;
use sift_core::num::at;
use sift_core::time::{Clock, Deadline};
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_index::rows::{Span, Touched};
use sift_index::segment::{Cut, Derived, built};
use sift_index::vectors::{Extent, coded};
use sift_index::wording::{Weighted, Wording};
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Hit, LATE, Learned, Offer, Request, Scope};
use sift_search::search;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_store::manifest::{Attached, Layered, Manifest, catalog_name, vector_name};
use sift_testkit::catalogs::encoded;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::meaning::encode;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::clustering::Plain;
use crate::cutting::clustered_by_row;

type Tested = Result<(), Box<dyn std::error::Error>>;

const SEGMENTS: usize = 5;
const ROWS: usize = 3;
const AMPLE: u64 = 1 << 20;
const SIZE: usize = 100_000;
const LARGE: u32 = 24_000;
const ESTIMATED: u32 = 3_400;
const RANGE: u32 = 128;
const WIDTH: u32 = 128;
const ONE_READ: Duration = Duration::from_millis(1);

#[derive(Clone, Copy)]
struct Stretch {
    kind: &'static str,
    from: u64,
    until: u64,
}

const fn whole(kind: &'static str) -> Stretch {
    Stretch { kind, from: 0, until: u64::MAX }
}

struct Slow {
    inner: Arc<Memory>,
    clock: Arc<Ticking>,
    stretch: Stretch,
}

impl Space for Slow {}

impl Files for Slow {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let read = self.inner.read(path, from, length, deadline)?;
        let Stretch { kind, from: first, until } = self.stretch;
        let slow = path.to_string_lossy().contains(kind) && (first..until).contains(&from);
        self.clock.rest(if slow { ONE_READ } else { Duration::ZERO });
        Ok(read)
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

struct Paced {
    files: Arc<Memory>,
    ticking: Arc<Ticking>,
    learned: Learned,
    idle: Pool,
}

impl Paced {
    fn within(&self, asked: &str, stretch: Stretch, budget: u64) -> Result<Answer, Box<dyn std::error::Error>> {
        let clock: Arc<dyn Clock> = Arc::<Ticking>::clone(&self.ticking);
        let slow = Slow { inner: Arc::clone(&self.files), clock: Arc::clone(&self.ticking), stretch };
        let cold = Collection::open(Arc::new(slow), clock, Path::new("store"), Arc::new(Alone))?;
        let scopes = [Scope { name: NAME.to_owned(), collection: Arc::new(cold) }];
        self.ticking.tick(Duration::from_micros(1));
        let deadline = Deadline::within(self.ticking.as_ref(), Duration::from_micros(budget));
        Ok(search(&self.idle, &scopes, &Request::one(asked, SIZE), deadline, &self.learned)?)
    }

    fn least(
        &self,
        asked: &str,
        stretch: Stretch,
        reached: impl Fn(&Answer) -> bool,
    ) -> Result<u64, Box<dyn std::error::Error>> {
        let (mut under, mut over) = (0, AMPLE);
        while under < over {
            let middle = u64::midpoint(under, over);
            if reached(&self.within(asked, stretch, middle)?) {
                over = middle;
            } else {
                under = middle.saturating_add(1);
            }
        }
        Ok(over)
    }

    fn shown_in_half_the_time(&self, asked: &str, kind: &'static str) -> Result<usize, Box<dyn std::error::Error>> {
        let full = self.within(asked, whole(kind), AMPLE)?;
        assert_eq!((full.partial, full.hits.len()), (None, SEGMENTS * ROWS), "{asked}");
        let least = self.least(asked, whole(kind), |answer| answer.partial.is_none())?;
        let cut = self.within(asked, whole(kind), least.div_euclid(2))?;
        assert!(cut.partial.is_some_and(|told| told.ends_with(LATE)), "{asked}");
        let read = |hit: &&Hit| full.hits.iter().any(|other| other.at == hit.at && other.text == hit.text);
        Ok(cut.hits.iter().filter(read).count())
    }

    fn first_shown(&self, asked: &str, stretch: Stretch) -> Result<u64, Box<dyn std::error::Error>> {
        self.least(asked, stretch, |answer| answer.hits.iter().any(|hit| !hit.text.is_empty()))
    }
}

fn fleet() -> Result<Paced, Box<dyn std::error::Error>> {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    for segment in 0..SEGMENTS {
        for number in 0..ROWS {
            kit.tree
                .put(&format!("{segment}-{number}.md"), &format!("# Ferry {segment}\n\nthe herd crosses at {number}"));
        }
        kit.sync()?;
    }
    assert_eq!(kit.collection.snapshot().parts().len(), SEGMENTS);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    encode(&kit, &encoder, Duration::from_secs(60))?;
    let idle = Pool::start(0, Arc::new(Still::default()))?;
    Ok(Paced {
        files: Arc::clone(&kit.files),
        ticking,
        learned: Learned { meaning: Offer::Ready(encoder), ranking: Offer::Off },
        idle,
    })
}

fn line(number: u32) -> Cut {
    let term = |text: &str| Weighted { text: text.to_owned(), impact: 9 };
    Cut {
        span: Span { content: 0, first_line: number, last_line: number, from: 0, to: 8 },
        touched: Touched::default(),
        key: u128::from(number).to_le_bytes(),
        terms: Wording::of(vec![term("the"), term("herd")]),
        marked: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filing {
    Plain,
    Clustered,
}

fn herd(rows: u32, filing: Filing) -> Result<Paced, Box<dyn std::error::Error>> {
    let ticking = Arc::new(Ticking::default());
    let clock: Arc<dyn Clock> = Arc::<Ticking>::clone(&ticking);
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    let collection = Collection::open(Arc::<Memory>::clone(&files), clock, Path::new("store"), Arc::new(Alone))?;
    let hash = ContentHash::of(b"a herd");
    let text = vec!["the herd"; at(rows)].join("\n");
    let cuts = (1..=rows).map(line).collect();
    let draft = Derived { hash, converted: plain(&text), fields: Vec::new(), cuts, convert: None };
    let mut segment = built(&collection, collection.fresh(), vec![draft])?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[])));
    let span = Extent { first: 0, rows, width: WIDTH };
    let codes = Seeded::new(3).bytes(at(rows).saturating_mul(at(WIDTH)));
    let (id, name) = (collection.fresh(), vector_name(segment.id, 9));
    let imprint = if filing == Filing::Clustered {
        let plain = Plain { collection: &collection, name, span, codes };
        let imprint = clustered_by_row(&plain, &plain.codes)?;
        collection.files().promote(&plain.name)?;
        imprint
    } else {
        collection.files().place(&name, &coded(span, &codes))?
    };
    segment.parts = vec![Attached { id: 9, first: 0, rows, imprint }];
    let state = State::Held { size: 1, changed: 1, content: Some(hash) };
    let entry = Entry { path: "herd.txt".to_owned(), state };
    let listed = collection.files().place(&catalog_name(id), &encoded(&[entry])?)?;
    let encoder_key = Some(encoder.model().weights);
    let catalogs = vec![Layered { id, imprint: listed }];
    let manifest =
        Manifest { segments: vec![segment], catalogs, encoder: encoder_key, documents: 1, ..Manifest::default() };
    collection.turn().publish(manifest)?;
    let learned = Learned { meaning: Offer::Ready(encoder), ranking: Offer::Off };
    Ok(Paced { files, ticking, learned, idle: Pool::start(0, Arc::new(Still::default()))? })
}

#[test]
fn a_quoted_text_is_shown_from_a_large_segment_in_less_time_than_the_scoring_of_all_of_it_takes() -> Tested {
    let words = Paced { learned: Learned::default(), ..herd(LARGE, Filing::Plain)? };
    let shown = words.first_shown("\"the herd\"", whole(".none"))?;
    assert!(shown < u64::from(LARGE / RANGE), "shown after {shown} looks at the clock");
    Ok(())
}

fn assert_shown_before_all_is_read(rows: u32, filing: Filing) -> Tested {
    let large = herd(rows, filing)?;
    let codes = u64::from(rows.saturating_mul(WIDTH));
    let slow = match filing {
        Filing::Plain => Stretch { kind: ".vec", from: 0, until: codes / 8 },
        Filing::Clustered => Stretch { kind: ".vec", from: codes.saturating_mul(2), until: u64::MAX },
    };
    let steps = large.within("boat", slow, AMPLE)?.steps;
    let whole = steps.iter().find(|timed| timed.step == "vectors").ok_or("the step")?.took;
    assert!(whole > ONE_READ.saturating_mul(2), "the slow part is read in more than one step: {whole:?}");
    let shown = Duration::from_micros(large.first_shown("boat", slow)?);
    assert!(shown < whole, "{filing:?}: shown after {shown:?}, all is read after {whole:?}");
    Ok(())
}

#[test]
fn a_large_plain_file_of_vectors_shows_something_before_all_its_signs_were_scanned() -> Tested {
    assert_shown_before_all_is_read(LARGE, Filing::Plain)
}

#[test]
fn a_clustered_file_shows_something_before_all_the_clusters_chosen_were_estimated() -> Tested {
    assert_shown_before_all_is_read(ESTIMATED, Filing::Clustered)
}

#[test]
fn a_search_whose_time_runs_out_while_it_gathers_shows_what_it_had_found_by_then() -> Tested {
    let by_meaning = fleet()?;
    let by_words = Paced { learned: Learned::default(), ..fleet()? };
    let shown = [
        by_meaning.shown_in_half_the_time("boat", ".vec")?,
        by_words.shown_in_half_the_time("ferry", ".lex")?,
        by_words.shown_in_half_the_time("\"the herd\"", ".lex")?,
        by_words.shown_in_half_the_time("\"the herd\"", ".text")?,
    ];
    let some = shown.map(|hits| (1..SEGMENTS * ROWS).contains(&hits));
    assert_eq!(some, [true; 4], "by meaning, by words, by a phrase whose words or whose texts are slow: {shown:?}");
    Ok(())
}
