use sift_core::hash::ContentHash;
use sift_store::catalog::{Entry, Stamp, State, Trial};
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

#[test]
fn the_row_of_a_file_that_holds_others_keeps_the_converter_it_was_read_by_and_counts_as_a_document() -> Tested {
    let (content, converter) = (ContentHash::of(b"listing"), Conversion { name: "zip".to_owned(), version: 4 });
    let state = State::Unfolded { size: 6, changed: 2, content, converter };
    let pack = Entry { path: "pack.zip".to_owned(), state };
    let rig = Rig::new();
    rig.put(1, std::slice::from_ref(&pack))?;
    let catalog = rig.open(&[1])?;
    assert_eq!(catalog.get(rig.io(), "pack.zip")?.as_ref(), Some(&pack));
    assert_eq!(pack.state.stamp(), Some(Stamp { size: 6, changed: 2 }));
    assert_eq!(pack.state.content(), Some(&content));
    assert_eq!(catalog.holders(rig.io(), &content, usize::MAX)?, ["pack.zip"]);
    Ok(())
}

#[test]
fn a_row_under_another_size_and_time_keeps_all_else_it_says_and_a_gone_one_has_neither() {
    let (content, converter) = (ContentHash::of(b"listing"), Conversion { name: "zip".to_owned(), version: 4 });
    let trial = Some(Trial { converter: converter.clone(), memory: Some(512), millis: None });
    let rows = |size, changed| {
        let (converter, trial, reason) = (converter.clone(), trial.clone(), "refused".to_owned());
        [
            State::Entered { size, changed, content: Some(content) },
            State::Entered { size, changed, content: None },
            State::Unfolded { size, changed, content, converter },
            State::Failed { size, changed, reason, trial },
            State::Gone,
        ]
    };
    assert_eq!(rows(6, 2).map(|state| state.stamped(Stamp { size: 9, changed: 4 })), rows(9, 4));
}
