use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::stream::Allowance;
use sift_search::answer::{Learned, Offer, Request, Scope};
use sift_search::{Counted, search_counted};
use sift_store::failure::Failure;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::memory::fail_a_read;

use crate::clustering::{file_by_cluster, refiled, sheet, synced_whole};
use crate::cutting::{ROWS_A_CALL, a_cluster_for_each_row};

type Tested = Result<(), Box<dyn std::error::Error>>;

const SHEET_ROWS: u32 = 128;
const SIZE: usize = 100_000;
const COPIES: u64 = 43;
const FEWEST_COMPARED: u64 = 80_000;
const TWINS: [[&str; 2]; 2] = [["automobile", "car"], ["blossom", "flower"]];
const NOTES: [(&str, &str); 4] =
    [("car.md", "car"), ("wheel.md", "car car wheel"), ("flower.md", "flower"), ("leaf.md", "flower flower leaf")];

#[derive(Clone, Copy)]
enum Filed {
    Plain,
    ByRow,
    Grouped,
}

struct Yard {
    kit: Kit,
    rows: u64,
    clusters: u64,
}

fn encoder() -> Arc<dyn Encoder> {
    Arc::new(Fake::with("model", Manner { most_rows: Some(ROWS_A_CALL), ..Manner::aliased(&TWINS) }))
}

fn yard(documents: &[(String, String)], stored: Filed) -> Result<Yard, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (name, text) in documents {
        kit.tree.put(name, text);
    }
    synced_whole(&kit)?;
    encode(&kit, &encoder(), Duration::from_secs(60))?;
    match stored {
        Filed::Plain => {}
        Filed::ByRow => refiled(&kit, a_cluster_for_each_row)?,
        Filed::Grouped => file_by_cluster(&kit, Allowance::default())?,
    }
    let snapshot = kit.collection.snapshot();
    let files: Vec<(u32, u32)> = snapshot
        .parts()
        .iter()
        .flat_map(|part| part.vectors.iter())
        .map(|file| (file.rows(), file.clustering().clusters))
        .collect();
    let rows = files.iter().map(|file| u64::from(file.0)).sum();
    let clusters = files.iter().map(|file| u64::from(file.1)).sum();
    Ok(Yard { kit, rows, clusters })
}

fn noted(notes: &[(&str, &str)]) -> Vec<(String, String)> {
    notes.iter().map(|(name, words)| ((*name).to_owned(), format!("# {words}\n\n{words}\n"))).collect()
}

fn sheets(count: u32) -> Vec<(String, String)> {
    let sheet = |number| (format!("a{number}.md"), sheet(&format!("a{number}x"), SHEET_ROWS));
    let mut all: Vec<(String, String)> = (0..count).map(sheet).collect();
    all.extend(noted(&NOTES));
    all
}

fn named(prefix: &str, yard: &Yard, count: u64) -> impl Iterator<Item = Scope> {
    (0..count)
        .map(move |number| Scope { name: format!("{prefix}{number}"), collection: Arc::clone(&yard.kit.collection) })
}

fn asked(yard: &Yard, scopes: &[Scope], request: &Request) -> Result<Counted, Box<dyn std::error::Error>> {
    let learned = Learned { meaning: Offer::Ready(encoder()), ranking: Offer::Off, ..Learned::default() };
    Ok(search_counted(&yard.kit.pool, scopes, request, &learned)?)
}

fn places(counted: &Counted, most: usize) -> BTreeSet<String> {
    let inner = counted.answer.hits.iter().filter_map(|hit| hit.at.split_once('/').map(|(_, at)| at.to_owned()));
    let mut seen = Vec::new();
    for at in inner {
        if !seen.contains(&at) {
            seen.push(at);
        }
    }
    seen.into_iter().take(most).collect()
}

fn located(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| format!("{name}:1-3")).collect()
}

#[test]
fn a_store_skimmed_by_sketch_answers_as_one_whose_rows_are_all_compared() -> Tested {
    let documents = sheets(16);
    let whole = yard(&documents, Filed::Plain)?;
    let skimmed = yard(&documents, Filed::ByRow)?;
    let expected = [["car.md", "wheel.md"], ["flower.md", "leaf.md"]];
    for ([word, _], notes) in TWINS.iter().zip(expected) {
        let request = Request::one(word, SIZE);
        let plain = asked(&whole, &named("s", &whole, COPIES).collect::<Vec<_>>(), &request)?;
        let found = asked(&skimmed, &named("s", &skimmed, COPIES).collect::<Vec<_>>(), &request)?;
        assert_eq!((places(&plain, 2), places(&found, 2)), (located(&notes), located(&notes)), "{word}");
        assert_eq!(found.answer.partial, None, "{word}");
        let held = COPIES * skimmed.clusters;
        assert!((FEWEST_COMPARED..held).contains(&found.counts.centres), "{} of {held}", found.counts.centres);
    }
    Ok(())
}

#[test]
fn rows_no_more_than_four_times_the_entries_have_every_centre_compared() -> Tested {
    let yard = yard(&sheets(16), Filed::ByRow)?;
    assert_eq!((yard.rows * 38 <= 80_000, yard.rows * 39 > 80_000), (true, true), "{}", yard.rows);
    let compared = |scopes| -> Result<u64, Box<dyn std::error::Error>> {
        let scopes: Vec<Scope> = named("s", &yard, scopes).collect();
        Ok(asked(&yard, &scopes, &Request::one("automobile", 2_000))?.counts.centres)
    };
    assert_eq!([compared(2)?, compared(38)?], [2 * yard.clusters, 38 * yard.clusters]);
    let skimmed = compared(39)?;
    assert!(skimmed > 0 && skimmed < 39 * yard.clusters, "{skimmed} of {}", 39 * yard.clusters);
    Ok(())
}

#[test]
fn each_phrasing_of_a_search_is_compared_at_a_bar_of_its_own() -> Tested {
    let yard = yard(&sheets(16), Filed::ByRow)?;
    let scopes: Vec<Scope> = named("s", &yard, COPIES).collect();
    let compared = |queries: &[&str]| -> Result<u64, Box<dyn std::error::Error>> {
        let queries = queries.iter().map(|query| (*query).to_owned()).collect();
        let request = Request { queries, ..Request::one("", 2_000) };
        Ok(asked(&yard, &scopes, &request)?.counts.centres)
    };
    let (one, other) = (compared(&["automobile"])?, compared(&["blossom"])?);
    assert_eq!(compared(&["automobile", "blossom"])?, one + other);
    let some = FEWEST_COMPARED..COPIES * yard.clusters;
    assert!(some.contains(&one) && some.contains(&other), "{one} and {other}");
    Ok(())
}

#[test]
fn segments_whose_centres_lie_elsewhere_are_compared_at_one_bar() -> Tested {
    let far = yard(&sheets(16), Filed::Grouped)?;
    let near = yard(&[("cars.md".to_owned(), "# car\n\ncar\n\n".repeat(2_560))], Filed::Grouped)?;
    let both = |copies| -> Result<Counted, Box<dyn std::error::Error>> {
        let scopes: Vec<Scope> = named("far", &far, 40).chain(named("near", &near, copies)).collect();
        asked(&far, &scopes, &Request::one("automobile", 2_000))
    };
    let (found, short) = (both(49)?, both(48)?.counts.centres);
    assert_eq!(found.counts.centres, 49 * near.clusters, "{} rows beside {}", near.rows, far.rows);
    assert!(short > 48 * near.clusters, "{short} with {} rows in each near segment", near.rows);
    let first = found.answer.hits.first().map(|hit| hit.at.starts_with("near"));
    assert_eq!((first, found.answer.partial), (Some(true), None));
    Ok(())
}

#[test]
fn a_filter_that_lets_few_rows_pass_has_every_centre_compared() -> Tested {
    let yard = yard(&sheets(16), Filed::Grouped)?;
    let scopes: Vec<Scope> = named("s", &yard, 40).collect();
    let request = Request::one("automobile", 2_000);
    let open = asked(&yard, &scopes, &request)?.counts.centres;
    let filtered = Request { filter: Some("type = a0x".to_owned()), ..request };
    let narrowed = asked(&yard, &scopes, &filtered)?;
    assert_eq!((open < 40 * yard.clusters, narrowed.counts.centres), (true, 40 * yard.clusters), "{open}");
    let elsewhere = narrowed.answer.hits.iter().filter(|hit| !hit.at.contains("/a0.md")).count();
    assert_eq!((narrowed.answer.hits.is_empty(), elsewhere), (false, 0));
    Ok(())
}

#[test]
fn a_segment_scanned_whole_and_a_file_of_one_cluster_answer_beside_a_skimmed_store() -> Tested {
    let large = yard(&sheets(16), Filed::Grouped)?;
    let plain = yard(&noted(&[("car.md", "car car road")]), Filed::Plain)?;
    let tiny = yard(&noted(&[("car.md", "car")]), Filed::Grouped)?;
    assert_eq!((plain.clusters, tiny.clusters), (0, 1));
    let scopes: Vec<Scope> =
        named("large", &large, 40).chain(named("plain", &plain, 1)).chain(named("tiny", &tiny, 1)).collect();
    let found = asked(&large, &scopes, &Request::one("automobile", SIZE))?;
    let held = |scope: &str| found.answer.hits.iter().any(|hit| hit.at.starts_with(scope));
    assert_eq!((held("plain0/car.md"), held("tiny0/car.md"), &found.answer.partial), (true, true, &None));
    let every = 40 * large.clusters + 1;
    assert!(found.counts.centres < every, "{} of {every}", found.counts.centres);
    Ok(())
}

#[test]
fn centres_that_cannot_be_read_are_told_and_add_no_passage() -> Tested {
    let large = yard(&sheets(16), Filed::Grouped)?;
    let shut = yard(&noted(&[("car.md", "car")]), Filed::Grouped)?;
    fail_a_read(
        &shut.kit.files.faults,
        ".vec-",
        Failure::Refused { path: "held".into(), reason: "another program holds it".to_owned() },
    );
    let scopes: Vec<Scope> = named("large", &large, 40).chain(named("shut", &shut, 1)).collect();
    let request = Request::one("automobile", SIZE);
    let found = asked(&large, &scopes, &request)?;
    let held = |counted: &Counted| counted.answer.hits.iter().any(|hit| hit.at.starts_with("shut0/"));
    let told = "shut0 was searched in part, as some of its store could not be read: search again, and sync it if \
                this stays";
    assert_eq!((held(&found), found.answer.partial.as_deref()), (false, Some(told)));
    let again = asked(&large, &scopes, &request)?;
    assert_eq!((held(&again), again.answer.partial), (true, None));
    Ok(())
}
