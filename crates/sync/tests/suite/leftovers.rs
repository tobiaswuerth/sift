use sift_store::manifest::Manifest;
use sift_testkit::kit::Kit;

use crate::support::{put, sized};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn unnamed(kit: &Kit, manifest: &Manifest) -> Vec<String> {
    let named = manifest.names();
    let held = kit.files.faults.paths().into_iter().map(|path| path.to_string_lossy().replace('\\', "/"));
    held.filter_map(|path| path.strip_prefix("store/").map(str::to_owned))
        .filter(|name| !named.contains(name))
        .collect()
}

#[test]
fn a_sync_leaves_no_file_that_its_state_does_not_name_though_layers_are_folded_and_segments_merged() -> Tested {
    let kit = Kit::new()?;
    for round in 0..24 {
        put(&kit, round, 1);
        sized(&kit, 1)?;
        kit.collection.files().sweep()?;
        let snapshot = kit.collection.snapshot();
        assert_eq!(unnamed(&kit, snapshot.manifest()), Vec::<String>::new(), "round {round}");
    }
    Ok(())
}
