use std::sync::Arc;

use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_store::manifest::{Attached, vector_name};
use sift_testkit::kit::{Kit, filled};

use crate::rig::Tested;
use crate::vectors::vectored;

const WIDTH: u32 = 8;

fn attach(kit: &Kit) -> Result<Arc<Collection>, Box<dyn std::error::Error>> {
    let before = kit.collection.snapshot();
    let mut manifest = before.manifest().clone();
    for segment in &mut manifest.segments {
        let id = kit.collection.fresh();
        let rows = vec![vec![1.0_f32; 8]; usize::try_from(segment.rows)?];
        let imprint = kit.collection.files().place(&vector_name(segment.id, id), &vectored(0, WIDTH, &rows))?;
        segment.parts.push(Attached { id, first: 0, rows: segment.rows, imprint });
    }
    kit.collection.turn().publish(manifest)?;
    Ok(Arc::clone(&kit.collection))
}

fn spans(snapshot: &Snapshot) -> Vec<Vec<(u32, u32, u32)>> {
    let held = |part: &sift_index::snapshot::Part| {
        part.vectors.iter().map(|vectors| (vectors.first(), vectors.rows(), vectors.width())).collect()
    };
    snapshot.parts().iter().map(held).collect()
}

#[test]
fn attached_vectors_are_opened_again_with_the_store_and_kept_by_the_next_snapshot() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let collection = attach(&kit)?;
    let published = collection.snapshot();
    assert_eq!(published.parts().len(), published.manifest().segments.len());
    let expected: Vec<Vec<(u32, u32, u32)>> =
        published.parts().iter().map(|part| vec![(0, part.opened.rows.count(), WIDTH)]).collect();
    assert_eq!(spans(&published), expected);

    let manifest = published.manifest().clone();
    let next = collection.turn().publish(manifest)?;
    for (old, new) in published.parts().iter().zip(next.parts()) {
        assert!(Arc::ptr_eq(&old.opened, &new.opened));
        assert!(old.vectors.iter().zip(&new.vectors).all(|(one, two)| Arc::ptr_eq(one, two)));
    }

    let again = kit.again(&Arc::new(kit.files.faults.restarted()))?;
    let reopened = again.collection.snapshot();
    assert_eq!(reopened.manifest(), next.manifest());
    assert_eq!(spans(&reopened), spans(&next));
    Ok(())
}
