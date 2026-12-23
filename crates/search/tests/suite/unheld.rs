use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::help::Alone;
use sift_core::markup::markdown;
use sift_core::passages::Policy;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_index::segment::built;
use sift_search::answer::{Learned, Request, Scope};
use sift_search::search;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::manifest::{Layered, Manifest, Segment, catalog_name};
use sift_sync::convert::drafted;
use sift_testkit::catalogs::encoded;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn held(path: &str, text: &str) -> Entry {
    let content = Some(ContentHash::of(text.as_bytes()));
    Entry { path: path.to_owned(), state: State::Held { size: 1, changed: 1, content } }
}

fn segment(collection: &Collection, texts: &[&str]) -> Result<Segment, Failure> {
    let drafts =
        texts.iter().map(|text| drafted(ContentHash::of(text.as_bytes()), markdown(text), &[], Policy::STANDARD));
    built(collection, collection.fresh(), drafts.collect())
}

#[test]
fn a_text_that_no_live_document_holds_is_not_answered() -> Tested {
    let clock = Arc::new(Still::default());
    let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let collection = Arc::new(Collection::open(
        Arc::new(Memory::from(shared)),
        Arc::<Still>::clone(&clock),
        "store".as_ref(),
        Arc::new(Alone),
    )?);
    let first = segment(&collection, &["alpha shared", "beta shared"])?;
    let layer = collection.fresh();
    let imprint = collection.files().place(&catalog_name(layer), &encoded(&[held("a.md", "alpha shared")])?)?;
    collection.turn().publish(Manifest {
        segments: vec![first],
        catalogs: vec![Layered { id: layer, imprint }],
        documents: 1,
        ..Manifest::default()
    })?;
    let pool = sift_sched::pool::Pool::start(2, Arc::<Still>::clone(&clock))?;
    let scopes = vec![Scope { name: "held".to_owned(), collection }];
    let ask = |query: &str| {
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
        search(&pool, &scopes, &Request::one(query, 10_000), deadline, &Learned::default())
    };
    let both = ask("shared")?;
    assert_eq!(both.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["held/a.md:1-1"]);
    assert_eq!(ask("beta")?.hits.len(), 0);
    pool.close()?;
    Ok(())
}
