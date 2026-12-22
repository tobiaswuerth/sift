use std::sync::Arc;
use std::time::Duration;

use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::stream::{Allowance, Pouring, Sink, write};
use sift_index::vectors::{Clustering, Extent};
use sift_store::container::Packer;
use sift_store::manifest::{Attached, vector_name};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

type Tested = Result<(), Box<dyn std::error::Error>>;

const FILLERS: u32 = 400;

fn section(number: u32) -> String {
    format!("# s{number}\n\nword{number}\n\n")
}

fn file_by_cluster(kit: &Kit) -> Tested {
    let collection = &kit.collection;
    let turn = collection.turn();
    let snapshot = turn.snapshot();
    let part = snapshot.parts().first().ok_or("a segment")?;
    let plain = part.vectors.first().ok_or("its vectors")?;
    let span = Extent { first: 0, rows: plain.rows(), width: plain.width() };
    let codes = plain.codes(collection.bulk(), 0..span.rows)?;
    let id = collection.fresh();
    let name = vector_name(part.opened.id, id);
    let mut packer = Packer::begin(collection.files().draft(&name)?, "codes")?;
    let pour = |mut sink: &mut Sink<'_>| codes.chunks_exact(at(span.width)).try_for_each(&mut sink);
    let pouring = Pouring { collection, io: collection.bulk(), name: &name, span, allowance: Allowance::default() };
    write(&pouring, &pour, &mut packer)?;
    let imprint = packer.finish()?;
    collection.files().promote(&name)?;
    let mut manifest = snapshot.manifest().clone();
    for segment in &mut manifest.segments {
        segment.parts = vec![Attached { id, first: 0, rows: span.rows, imprint }];
    }
    turn.publish(manifest)?;
    Ok(())
}

#[test]
fn a_passage_of_a_segment_stored_by_cluster_is_found_first_by_its_meaning() -> Tested {
    let kit = Kit::new()?;
    let sections: Vec<String> = (0..FILLERS).map(section).collect();
    kit.tree.put("big.md", &sections.concat());
    kit.tree.put("car.md", "# car\n\ncar\n");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["automobile", "car"]])));
    encode(&kit, &encoder, Duration::from_secs(60))?;
    file_by_cluster(&kit)?;
    let snapshot = kit.collection.snapshot();
    let files = snapshot.parts().iter().flat_map(|part| part.vectors.iter());
    let shapes: Vec<(u32, bool)> =
        files.map(|file| (file.rows(), file.clustering() != Clustering::default())).collect();
    assert_eq!(shapes, [(FILLERS.saturating_add(1), true)]);
    let answer = meant(&kit, "automobile", 2_000, Some(&encoder))?;
    let first = answer.hits.first().map(|hit| hit.at.as_str());
    assert_eq!((first, answer.partial.as_deref()), (Some("kit/car.md:1-3"), None));
    Ok(())
}
