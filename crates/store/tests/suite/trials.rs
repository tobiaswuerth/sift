use sift_store::catalog::{Entry, Exhausted, State, Trial};
use sift_store::manifest::Conversion;

use crate::catalog::Rig;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_failed_row_keeps_the_converter_and_the_limit_it_failed_under() -> Tested {
    let converter = Conversion { name: "word".to_owned(), version: 7 };
    let under = |exhausted| Some(Trial { converter: converter.clone(), exhausted });
    let memory = |bytes| under(Some(Exhausted::Memory { bytes }));
    let patience = |millis| under(Some(Exhausted::Patience { millis }));
    let trials = [None, under(None), memory(0), memory(u64::MAX), patience(0), patience(30_000)];
    let failed = |trial| State::Failed { size: 5, changed: 7, reason: "refused".to_owned(), trial };
    let named = trials.into_iter().zip('a'..);
    let rows: Vec<Entry> = named.map(|(trial, path)| Entry { path: path.to_string(), state: failed(trial) }).collect();
    let rig = Rig::new();
    rig.put(1, &rows)?;
    let catalog = rig.open(&[1])?;
    assert_eq!(rig.scanned(&catalog, "", usize::MAX)?, rows);
    Ok(())
}
