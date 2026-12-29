use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_index::collection::Collection;
use sift_testkit::seeded::Seeded;

use crate::harness::{Event, Seen, carried_out, content, done, held_texts, is_read, undrawn};
use crate::opening::listed;
use crate::rig::{Rig, Tested};

const PATHS: [&str; 5] = ["akten/a.pdf", "akten/b.pdf", "c.pdf", "mail.zip#d.pdf", "写真/e.tif"];

fn any(seeded: &mut Seeded, from: &[&String]) -> Option<String> {
    let place = usize::try_from(seeded.below(wide(from.len()))).unwrap_or(0);
    from.get(place).map(|text| (*text).clone())
}

fn drawn_event(seeded: &mut Seeded, seen: &Seen) -> Event {
    let held: Vec<&String> = seen.held.values().collect();
    let known: Vec<&String> = seen.held.keys().chain(seen.entered.keys()).collect();
    match seeded.below(12) {
        0..=2 => {
            let listed = seen.held.values().filter_map(|text| seen.pictures.get(text)).flatten().copied();
            Event::Read(listed.filter(|_| seeded.below(2) == 0).collect())
        }
        3..=5 => any(seeded, &held).map_or(Event::Fold, Event::HandOver),
        6 => any(seeded, &known).map_or(Event::Fold, Event::Lose),
        7 => any(seeded, &known).map_or(Event::Fold, Event::Repeat),
        8 => Event::Fold,
        _ => {
            let path = PATHS.get(usize::try_from(seeded.below(5)).unwrap_or(0)).copied().unwrap_or("a.pdf");
            let shared = any(seeded, &held).filter(|_| seeded.below(3) == 0);
            let text = shared.unwrap_or_else(|| format!("# {} {}\n{path}", seeded.word(), seeded.draw()));
            let pictures = (0..=seeded.below(3)).map(|_| seeded.below(12)).collect();
            Event::Hold { path: path.to_owned(), text, pictures }
        }
    }
}

struct Readable {
    read: BTreeSet<u64>,
}

impl Readable {
    fn after(mut self, seen: &Seen, event: &Event) -> Self {
        if let Event::Read(pictures) = event {
            self.read.extend(pictures);
        }
        let shown: BTreeSet<u64> = seen.pictures.values().flatten().copied().collect();
        self.read.retain(|picture| shown.contains(picture));
        self
    }
}

fn hashed(texts: &BTreeMap<String, String>) -> BTreeMap<String, ContentHash> {
    texts.iter().map(|(path, text)| (path.clone(), content(text))).collect()
}

fn assert_stands(rig: &Rig, collection: &Collection, seen: &Seen, case: &str) -> Tested {
    let (io, snapshot) = (rig.io(), collection.snapshot());
    let held = held_texts(rig, collection)?;
    let mut entered = BTreeMap::new();
    snapshot.catalog().scan(io, "", &mut |entry| {
        entered.extend(entry.state.content().map(|text| (entry.path.clone(), *text)));
        true
    })?;
    assert_eq!((&held, &entered), (&hashed(&seen.held), &hashed(&seen.entered)), "{case}");
    for (path, text) in &held {
        assert_ne!(entered.get(path), Some(text), "{case}: {path} is held and entered");
        let elsewhere = entered.values().any(|other| other == text);
        assert_eq!(snapshot.place(io, text)?.is_some(), elsewhere, "{case}: what is held lies in no segment");
        let pages = seen.held.get(path).and_then(|version| seen.pictures.get(version)).map(Vec::len);
        assert_eq!(
            snapshot.holds().pages(io, text)?.map(|listed| listed.listed.len()),
            pages,
            "{case}: the pages {path} lists"
        );
    }
    let mut unplaced = Vec::new();
    for (path, text) in &entered {
        unplaced.extend(snapshot.place(io, text)?.is_none().then_some(path));
    }
    assert_eq!(unplaced, Vec::<&String>::new(), "{case}: what entered lies in a segment");
    let listed_pages: usize = seen
        .held
        .values()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|text| seen.pictures.get(text))
        .map(Vec::len)
        .sum();
    let count = snapshot.manifest().listed;
    assert_eq!((count.documents, count.pages), (wide(held.len()), wide(listed_pages)), "{case}");
    let files = if snapshot.manifest().number > 0 { listed(rig, "held")? } else { Vec::new() };
    let named: Vec<String> = snapshot.manifest().holds.iter().map(|named| named.layer.id.to_string()).collect();
    assert_eq!(BTreeSet::from_iter(files), BTreeSet::from_iter(named), "{case}: the files of held documents");
    Ok(())
}

fn assert_each_document_is_held_or_entered(first_number: u64) -> Tested {
    let (mut random, mut rig) = (Seeded::new(first_number), Rig::new());
    let (mut seen, mut readable) = (Seen::default(), Readable { read: BTreeSet::new() });
    let mut collection = rig.collection()?;
    let mut to_draw: Option<String> = None;
    let (mut killed, mut survived) = (0_u32, 0_u32);
    for step in 0..120 {
        let event = to_draw.clone().map_or_else(|| drawn_event(&mut random, &seen), Event::Draw);
        let number = collection.snapshot().manifest().number;
        let faults = &rig.files.faults;
        if random.below(3) == 0 {
            faults.crash_at(faults.changes().saturating_add(random.below(40)));
        }
        let ended = carried_out(&collection, &seen, &event);
        let crashed = faults.crashed();
        assert!(ended.is_ok() || crashed, "step {step}, {event:?}: {ended:?}");
        rig = Rig::over(Arc::new(rig.files.faults.restarted()));
        collection = rig.collection()?;
        let published = collection.snapshot().manifest().number > number;
        assert!(published || crashed, "step {step}: what was published is there");
        killed = killed.saturating_add(u32::from(!published));
        survived = survived.saturating_add(u32::from(crashed && published));
        if published {
            to_draw = undrawn(&seen, &event);
            seen = seen.after(&event);
            readable = readable.after(&seen, &event);
        }
        assert_stands(&rig, &collection, &seen, &format!("step {step}, {event:?}"))?;
        for picture in &readable.read {
            assert!(is_read(&rig, &collection, *picture)?, "step {step}, {event:?}: picture {picture} is read no more");
        }
    }
    assert!(killed > 5 && survived > 0, "{killed} kills before the manifest stood, {survived} after");
    Ok(())
}

#[test]
fn in_any_order_of_holds_readings_hand_overs_folds_and_kills_each_document_is_held_or_entered() -> Tested {
    assert_each_document_is_held_or_entered(7_330)
}

#[test]
fn in_another_order_of_holds_readings_hand_overs_folds_and_kills_each_document_is_held_or_entered_too() -> Tested {
    assert_each_document_is_held_or_entered(7_331)
}

fn begun(rig: &Rig) -> Result<Seen, Box<dyn std::error::Error>> {
    let (collection, mut seen) = (rig.collection()?, Seen::default());
    let version = |text: &str, pictures: &[u64]| Event::Hold {
        path: "scan.pdf".to_owned(),
        text: text.to_owned(),
        pictures: pictures.to_vec(),
    };
    done(&collection, &mut seen, &version("# One\nfirst", &[1]))?;
    done(&collection, &mut seen, &Event::HandOver("# One\nfirst".to_owned()))?;
    done(&collection, &mut seen, &version("# Two\nsecond", &[2, 3]))?;
    Ok(seen)
}

#[test]
fn a_held_version_is_in_no_segment_and_the_older_one_stays_until_one_manifest_enters_the_new() -> Tested {
    let rig = Rig::new();
    let mut seen = begun(&rig)?;
    let collection = rig.collection()?;
    assert_stands(&rig, &collection, &seen, "held beside its older version")?;
    let before = collection.snapshot().manifest().number;
    done(&collection, &mut seen, &Event::HandOver("# Two\nsecond".to_owned()))?;
    assert_eq!(collection.snapshot().manifest().number, before + 1);
    assert_eq!(seen.held, BTreeMap::new());
    assert_stands(&rig, &collection, &seen, "entered")
}

#[test]
fn a_kill_at_every_step_of_a_hold_a_reading_a_hand_over_and_a_fold_leaves_the_state_before_or_after() -> Tested {
    let another = Event::Hold { path: "b.pdf".to_owned(), text: "# Three\nthird".to_owned(), pictures: vec![4] };
    let events = [another, Event::Read(BTreeSet::from([2, 3])), Event::HandOver("# Two\nsecond".to_owned())];
    for event in events {
        let mut stood = Vec::new();
        for change in 0.. {
            let rig = Rig::new();
            let seen = begun(&rig)?;
            let (collection, faults) = (rig.collection()?, &rig.files.faults);
            let number = collection.snapshot().manifest().number;
            faults.crash_at(faults.changes().saturating_add(change));
            let ended = carried_out(&collection, &seen, &event);
            let reopened = Rig::over(Arc::new(faults.restarted()));
            let after = reopened.collection()?;
            let published = after.snapshot().manifest().number > number;
            let expected = if published { seen.after(&event) } else { seen };
            assert_stands(&reopened, &after, &expected, &format!("{event:?}, a kill at change {change}"))?;
            stood.push(published);
            if ended.is_ok() {
                break;
            }
        }
        assert!(stood.is_sorted() && stood.first() == Some(&false) && stood.last() == Some(&true), "{event:?}");
    }
    Ok(())
}
