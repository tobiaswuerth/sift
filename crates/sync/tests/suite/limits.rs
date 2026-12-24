use std::sync::Arc;
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::segment::built;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::convert::drafted;
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST_FILE: usize = 64 << 20;

struct Exact {
    bytes: Vec<u8>,
}

impl Source for Exact {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        Ok(Listing { files: vec![Listed { name: "exact.txt".to_owned(), size: 1, changed: 1 }], ..Listing::default() })
    }

    fn read(&self, _path: &str, _from: u64, most: u64) -> Result<Extract, Failure> {
        let count = usize::try_from(most).unwrap_or(0).min(MOST_FILE);
        let bytes = self.bytes.get(..count).unwrap_or_default().to_vec();
        Ok(Extract { bytes, stamp: Stamp { size: 1, changed: 1 } })
    }
}

#[test]
fn a_file_of_exactly_64_mib_is_read_and_indexed() -> Tested {
    let kit = Kit::new()?;
    let bytes = vec![b' '; MOST_FILE];
    let draft = drafted(ContentHash::of(&bytes), plain(""), &Vec::<FieldValue>::new(), Policy::STANDARD);
    let segment = built(&kit.collection, kit.collection.fresh(), vec![draft])?;
    let turn = kit.collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    manifest.segments.push(segment);
    turn.publish(manifest)?;
    let report = sync(&kit.pool, &kit.collection, Arc::new(Exact { bytes }), plan(3, Duration::from_secs(60)))?;
    assert_eq!((report.added, report.failures), (1, 0));
    Ok(())
}
