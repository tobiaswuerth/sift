use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::vectors::{Extent, coded};
use sift_search::answer::LACKING;
use sift_store::manifest::{Attached, vector_name};
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const ROWS: u32 = 3;

fn divide(kit: &Kit) -> Tested {
    let collection = &kit.collection;
    let turn = collection.turn();
    let snapshot = turn.snapshot();
    let mut manifest = snapshot.manifest().clone();
    let part = snapshot.parts().first().ok_or("a segment")?;
    let whole = part.vectors.first().ok_or("its vectors")?;
    let mut runs = Vec::new();
    for (first, end) in (0..ROWS).zip(1..) {
        let span = Extent { first, rows: 1, width: whole.width() };
        let codes = whole.codes(collection.bulk(), first..end)?;
        let signs = whole.bits(collection.bulk(), first..end)?;
        let id = collection.fresh();
        let imprint = collection.files().place(&vector_name(part.opened.id, id), &coded(span, &signs, &codes))?;
        runs.push(Attached { id, first, rows: 1, imprint });
    }
    manifest.segments.iter_mut().for_each(|segment| segment.parts.clone_from(&runs));
    turn.publish(manifest)?;
    Ok(())
}

#[test]
fn an_answer_says_how_much_meaning_covers_until_the_rows_of_a_lost_file_have_vectors_again() -> Tested {
    let kit = Kit::new()?;
    for number in 0..ROWS {
        kit.tree.put(&format!("docs/d{number}.txt"), &format!("ferry number{number}"));
    }
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    divide(&kit)?;
    let whole = meant(&kit, "ferry number2", 100_000, Some(&encoder))?;
    let lost = {
        let snapshot = kit.collection.snapshot();
        let segment = snapshot.manifest().segments.first().ok_or("a segment")?;
        let second = segment.parts.get(1).ok_or("a second vector file")?;
        Path::new("store").join(vector_name(segment.id, second.id))
    };
    kit.files.faults.damage(&lost, 30);
    let kit = kit.again(&Arc::new(kit.files.faults.restarted()))?;
    let torn = meant(&kit, "ferry number2", 100_000, Some(&encoder))?;
    encode(&kit, &encoder, EVERY)?;
    let healed = meant(&kit, "ferry number2", 100_000, Some(&encoder))?;
    let covering = format!("kit {LACKING}; meaning covers 33% of passages");
    assert_eq!((whole.partial, torn.partial, healed.partial), (None, Some(covering), None));
    assert_eq!(healed.hits, whole.hits);
    Ok(())
}
