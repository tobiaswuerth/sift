use sift_store::catalog::{Entry, State, Trial};
use sift_store::manifest::Conversion;

use crate::catalog::Rig;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_failed_row_keeps_the_converter_and_the_limits_it_failed_under() -> Tested {
    let converter = Conversion { name: "word".to_owned(), version: 7 };
    let limits = [None, Some(0), Some(30_000), Some(u64::MAX)];
    let under = |memory, millis| Some(Trial { converter: converter.clone(), memory, millis });
    let tried = limits.into_iter().flat_map(|memory| limits.map(|millis| under(memory, millis)));
    let trials = std::iter::once(None).chain(tried);
    let failed = |trial| State::Failed { size: 5, changed: 7, reason: "refused".to_owned(), trial };
    let named = trials.zip('a'..);
    let rows: Vec<Entry> = named.map(|(trial, path)| Entry { path: path.to_string(), state: failed(trial) }).collect();
    let rig = Rig::new();
    rig.put(1, &rows)?;
    let catalog = rig.open(&[1])?;
    assert_eq!(rig.scanned(&catalog, "", usize::MAX)?, rows);
    Ok(())
}
