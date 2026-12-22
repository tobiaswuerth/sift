use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::markdown;
use sift_core::num::at;
use sift_core::passages::Policy;
use sift_index::segment::built;
use sift_index::vectors::{Clustering, Extent, coded};
use sift_store::manifest::{Attached, vector_name};
use sift_sync::convert::drafted;
use sift_sync::merge::{Fold, Limits, due, joins};
use sift_testkit::seeded::Seeded;

use crate::rig::Rig;

type Tested = Result<(), Box<dyn std::error::Error>>;

const WIDE: u32 = 8;
const SHEET_ROWS: usize = 128;

struct Lone {
    rig: Arc<Rig>,
    segment: u64,
    file: u64,
    codes: Vec<u8>,
}

fn encoded_as_one_file(rows: u32) -> Result<Lone, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let headed: Vec<String> = (0..rows).map(|row| format!("# r{row}\n\nword\n\n")).collect();
    let texts = headed.chunks(SHEET_ROWS).map(<[String]>::concat);
    let drafts = texts.map(|text| {
        drafted(ContentHash::of(text.as_bytes()), markdown(&text), &Vec::<FieldValue>::new(), Policy::STANDARD)
    });
    let mut held = built(&rig.collection, rig.collection.fresh(), drafts.collect())?;
    let segment = held.id;
    let codes = Seeded::new(37).bytes(at(rows).saturating_mul(at(WIDE)));
    let file = rig.collection.fresh();
    let plain = coded(Extent { first: 0, rows, width: WIDE }, &vec![0; at(rows)], &codes);
    let imprint = rig.collection.files().place(&vector_name(segment, file), &plain)?;
    held.parts.push(Attached { id: file, first: 0, rows, imprint });
    let turn = rig.collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    manifest.segments.push(held);
    turn.publish(manifest)?;
    Ok(Lone { rig, segment, file, codes })
}

#[derive(Debug, PartialEq)]
struct Shelved {
    rows: u32,
    clustered: bool,
}

fn files(rig: &Rig) -> Vec<Shelved> {
    let snapshot = rig.collection.snapshot();
    let held = snapshot.parts().iter().flat_map(|part| part.vectors.iter());
    held.map(|file| Shelved { rows: file.rows(), clustered: file.clustering() != Clustering::default() }).collect()
}

#[test]
fn a_complete_segment_of_8192_rows_in_one_plain_file_is_filed_again_clustered_once() -> Tested {
    let held = encoded_as_one_file(8_192)?;
    let collection = &held.rig.collection;
    let fold = due(&collection.snapshot(), &|_| false, Limits::default());
    assert_eq!(fold, Some(Fold::Join { segment: held.segment, files: vec![held.file] }));
    joins(collection)?;
    assert_eq!(files(&held.rig), [Shelved { rows: 8_192, clustered: true }]);
    let after = collection.snapshot();
    let filed = after.parts().first().and_then(|part| part.vectors.first()).ok_or("a file")?;
    assert_eq!(filed.codes(collection.bulk(), 0..8_192)?, held.codes);
    let number = after.manifest().number;
    assert_eq!(due(&after, &|_| false, Limits::default()), None);
    joins(collection)?;
    assert_eq!(collection.snapshot().manifest().number, number);
    Ok(())
}

#[test]
fn a_complete_segment_of_8191_rows_keeps_its_plain_file() -> Tested {
    let held = encoded_as_one_file(8_191)?;
    let number = held.rig.collection.snapshot().manifest().number;
    joins(&held.rig.collection)?;
    assert_eq!(held.rig.collection.snapshot().manifest().number, number);
    assert_eq!(files(&held.rig), [Shelved { rows: 8_191, clustered: false }]);
    Ok(())
}
