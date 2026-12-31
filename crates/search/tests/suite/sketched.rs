use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::stream::Allowance;
use sift_search::answer::{Learned, Offer, Request, Scope};
use sift_search::search_counted;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;

use crate::clustering::{file_by_cluster, sheet, synced_whole};

type Tested = Result<(), Box<dyn std::error::Error>>;

const SHEETS: u32 = 16;
const SHEET_ROWS: u32 = 128;
const SCOPES: u64 = 100;

#[test]
fn of_the_centres_of_a_large_store_only_the_likeliest_by_sketch_are_compared_in_full() -> Tested {
    let kit = Kit::new()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["automobile", "car"]])));
    for number in 0..SHEETS {
        kit.tree.put(&format!("a{number}.md"), &sheet(&format!("a{number}x"), SHEET_ROWS));
    }
    kit.tree.put("car.md", "# car\n\ncar\n");
    synced_whole(&kit)?;
    encode(&kit, &encoder, Duration::from_secs(60))?;
    file_by_cluster(&kit, Allowance::default())?;
    let snapshot = kit.collection.snapshot();
    let files = snapshot.parts().iter().flat_map(|part| part.vectors.iter());
    let held: Vec<(u32, u32)> = files.map(|file| (file.rows(), file.clustering().clusters)).collect();
    let named = |number| Scope { name: format!("scope{number}"), collection: Arc::clone(&kit.collection) };
    let scopes: Vec<Scope> = (0..SCOPES).map(named).collect();
    let learned = Learned { meaning: Offer::Ready(encoder), ranking: Offer::Off, ..Learned::default() };
    let counted = search_counted(&kit.pool, &scopes, &Request::one("automobile", 2_000), &learned)?;
    let first = counted.answer.hits.first().map(|hit| hit.at.ends_with("/car.md:1-3"));
    assert_eq!((first, counted.answer.partial), (Some(true), None));
    assert_eq!((held, counted.counts.centres), (vec![(2_065, 46)], 2_800));
    Ok(())
}
