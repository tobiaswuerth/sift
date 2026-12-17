use std::sync::Arc;

use sift_index::collection::Collection;
use sift_index::vectors::vectored;
use sift_store::manifest::{Attached, vector_name};
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

const WIDTH: u32 = 8;

fn attach(kit: &Kit) -> Result<Arc<Collection>, Box<dyn std::error::Error>> {
    let before = kit.collection.snapshot();
    let mut manifest = before.manifest().clone();
    for segment in &mut manifest.segments {
        let id = kit.collection.fresh();
        let rows = vec![vec![1.0_f32; 8]; usize::try_from(segment.rows)?];
        kit.collection.place(&vector_name(segment.id, id), &vectored(0, WIDTH, &rows))?;
        segment.parts.push(Attached { id, first: 0, rows: segment.rows });
    }
    kit.collection.publish(manifest, before.catalog().to_vec())?;
    Ok(Arc::clone(&kit.collection))
}

#[test]
fn attached_vectors_are_opened_again_with_the_store_and_kept_by_the_next_snapshot() -> Tested {
    let kit = Kit::filled()?;
    kit.sync()?;
    let collection = attach(&kit)?;
    let published = collection.snapshot();
    assert!(!published.parts().is_empty());
    for part in published.parts() {
        let vectors: Vec<(u32, u32, u32)> =
            part.vectors.iter().map(|held| (held.first, held.rows, held.width)).collect();
        assert_eq!(vectors, [(0, part.opened.lexicon.rows(), WIDTH)]);
    }

    let manifest = published.manifest().clone();
    let next = collection.publish(manifest, published.catalog().to_vec())?;
    for (old, new) in published.parts().iter().zip(next.parts()) {
        assert!(Arc::ptr_eq(&old.opened, &new.opened));
        assert!(old.vectors.iter().zip(&new.vectors).all(|(one, two)| Arc::ptr_eq(one, two)));
    }

    let again = kit.again(&Arc::new(kit.files.restarted()))?;
    let reopened = again.collection.snapshot();
    assert_eq!(reopened.manifest(), next.manifest());
    let rows = |snapshot: &sift_index::snapshot::Snapshot| -> Vec<Vec<(u32, u32)>> {
        snapshot.parts().iter().map(|part| part.vectors.iter().map(|held| (held.first, held.rows)).collect()).collect()
    };
    assert_eq!(rows(&reopened), rows(&next));
    Ok(())
}
