use sift_core::hash::ContentHash;
use sift_store::catalog::{Entry, State};
use sift_store::manifest::{Layered, catalog_name};
use sift_testkit::catalogs::encoded;

use crate::rig::Rig;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_revived_content_copy_stays_in_a_segment_of_the_current_rules() -> Tested {
    let rig = Rig::new()?;
    let shared = "shared granite note".to_owned();
    let mut first = vec![shared.clone()];
    let mut second = vec![shared.clone()];
    for number in 0_usize..9 {
        first.push(format!("first alpha {number}"));
        second.push(format!("second beta {number}"));
    }
    rig.craft(&first)?;
    rig.craft(&second)?;
    let content = ContentHash::of(shared.as_bytes());
    let entry =
        Entry { path: "keep.txt".to_owned(), state: State::Entered { size: 1, changed: 1, content: Some(content) } };
    let layer = rig.collection.fresh();
    let imprint = rig.collection.files().place(&catalog_name(layer), &encoded(&[entry])?)?;
    let turn = rig.collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    manifest.catalogs.push(Layered { id: layer, imprint });
    if let Some(segment) = manifest.segments.get_mut(1) {
        segment.rules = 0;
    }
    turn.publish(manifest)?;
    rig.tree.put("change.txt", &shared);
    rig.sync(1)?;
    let snapshot = rig.collection.snapshot();
    let dead: Vec<u32> = snapshot.parts().iter().map(|part| part.dead.count()).collect();
    assert_eq!((snapshot.manifest().segments.len(), dead), (2, vec![0, 1]));
    Ok(())
}
