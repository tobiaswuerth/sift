use sift_engine::call::Wait;
use sift_engine::reply::MOST_FIELDS_LISTED;

use crate::rig::{Rig, Tested, listed, sync};

const NOTES: usize = 4;
const OWN: usize = 30;

#[test]
fn a_collection_with_more_fields_than_a_listing_holds_shows_the_widest_held_and_how_many_more_there_are() -> Tested {
    let rig = Rig::new()?;
    let written: Vec<[String; 2]> = (0..NOTES)
        .map(|note| {
            let own = (0..OWN).map(|field| format!("own{note}x{field:02}: a\n")).collect::<Vec<_>>().concat();
            [format!("n{note}.md"), format!("---\nyear: {note}\n{own}---\namber\n")]
        })
        .collect();
    let notes: Vec<(&str, &str)> = written.iter().map(|[name, text]| (name.as_str(), text.as_str())).collect();
    rig.add("notes", &rig.folder("notes", &notes)?)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let shown = listed(&engine)?.into_iter().next().ok_or("the collection is shown")?;
    let first = shown.fields.first().map(|field| field.name.as_str());
    assert_eq!((shown.fields.len(), shown.more_fields, first), (MOST_FIELDS_LISTED, 71, Some("year")));
    assert_eq!(MOST_FIELDS_LISTED, 50);
    Ok(())
}
