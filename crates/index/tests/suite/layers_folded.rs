use std::collections::BTreeSet;

use crate::harness::{Event, Seen, done, held_texts, is_read};
use crate::opening::listed;
use crate::rig::{Rig, Tested};

const NAMES: [&str; 4] = ["one", "two", "three", "four"];

fn text(name: &str) -> String {
    format!("# {name}\nscanned")
}

#[test]
fn four_files_alike_of_held_documents_of_pages_and_of_the_catalog_become_one_each_and_say_the_same() -> Tested {
    let rig = Rig::new();
    let (collection, mut seen) = (rig.collection()?, Seen::default());
    for (number, name) in (1..).zip(NAMES) {
        let held = Event::Hold { path: format!("{name}.pdf"), text: text(name), pictures: vec![number] };
        done(&collection, &mut seen, &held)?;
        done(&collection, &mut seen, &Event::Read(BTreeSet::from([number])))?;
    }
    for name in NAMES {
        done(&collection, &mut seen, &Event::Draw(text(name)))?;
    }
    let held = held_texts(&rig, &collection)?;
    assert_eq!((listed(&rig, "held")?.len(), listed(&rig, "pages")?.len()), (12, 4));
    done(&collection, &mut seen, &Event::Fold)?;
    assert_eq!(
        (listed(&rig, "held")?.len(), listed(&rig, "pages")?.len()),
        (9, 1),
        "the four newest of twelve, the drawings, became one"
    );
    assert_eq!((held_texts(&rig, &collection)?, held.len()), (held, 4));
    let read: Vec<u64> = (1..=5).filter(|number| is_read(&rig, &collection, *number).unwrap_or_default()).collect();
    assert_eq!(read, [1, 2, 3, 4]);
    for name in NAMES {
        done(&collection, &mut seen, &Event::HandOver(text(name)))?;
    }
    let catalogs = listed(&rig, "catalog")?.len();
    done(&collection, &mut seen, &Event::Fold)?;
    let mut entered = Vec::new();
    collection.snapshot().catalog().scan(rig.io(), "", &mut |entry| {
        entered.push(entry.path);
        true
    })?;
    assert_eq!((catalogs, listed(&rig, "catalog")?.len()), (4, 1));
    assert_eq!(entered, ["four.pdf", "one.pdf", "three.pdf", "two.pdf"]);
    Ok(())
}
