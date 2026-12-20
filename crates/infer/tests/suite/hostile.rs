use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::Tested;
use crate::common::{WIDTH, model};

#[test]
fn hostile_token_batches_are_refused() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let mut seeded = Seeded::new(17);
    for _ in 0..16 {
        let count = seeded.below(4);
        let mut rows = Vec::new();
        for _ in 0..count {
            let length = seeded.below(6);
            let mut row = Vec::new();
            for _ in 0..length {
                let hostile = seeded.below(100).saturating_add(60);
                row.push(u32::try_from(hostile)?);
            }
            rows.push(row);
        }
        match loaded.embed(&rows) {
            Ok(vectors) => assert_eq!(vectors.len(), rows.len().saturating_mul(WIDTH)),
            Err(error) => {
                let said = error.to_string();
                assert!(said.contains("invalid index") || said.contains("stack expects at least one tensor"), "{said}");
            }
        }
    }
    Ok(())
}
