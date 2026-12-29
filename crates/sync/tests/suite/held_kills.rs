use std::collections::{BTreeMap, BTreeSet, HashSet};

use sift_core::hash::ContentHash;
use sift_encode::WorkerFault;
use sift_store::holds::lists;
use sift_store::pages::readings_of;
use sift_store::readings::PictureAsked;
use sift_testkit::converter::{lay, nest};
use sift_testkit::drawer::DrawLot;
use sift_testkit::reader::{PageLot, pictured, whole};
use sift_testkit::seeded::Seeded;

use crate::nested::{Tested, outer};
use crate::paged::{assert_pages_add_up, scan};
use crate::reading_rig::{ReadingRig, asked, hash_shown, held, picture_of, reading_rig, restarted, stored, text};

const PICTURES: u32 = 6;
const HOLDER: &str = "deep/c.bb";
const NAMES: [&str; 3] = ["a.aa", "b.aa", HOLDER];
const ROUNDS: u64 = 6;
const SEEDS: u64 = 8;

pub(crate) struct Entered {
    pub(crate) texts: BTreeMap<String, ContentHash>,
}

pub(crate) fn entered(rig: &ReadingRig) -> Tested<Entered> {
    let mut texts = BTreeMap::new();
    rig.kit.collection.snapshot().catalog().scan(rig.kit.collection.working(), "", &mut |entry| {
        texts.extend(entry.state.content().map(|content| (entry.path.clone(), *content)));
        true
    })?;
    Ok(Entered { texts })
}

pub(crate) fn assert_each_document_stands_once(rig: &ReadingRig, case: &str) -> Tested {
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let Entered { texts } = entered(rig)?;
    for (path, content) in &texts {
        let copies = snapshot.places(io, content)?;
        let live = copies.iter().filter_map(|seat| {
            let part = snapshot.parts().get(usize::try_from(seat.part).ok()?)?;
            let mut rows = part.opened.rows.rows_of(io, seat.content).ok()?;
            rows.any(|row| !part.dead.contains(row)).then_some(seat.part)
        });
        assert_eq!(live.count(), 1, "{case}: {path} lies in one segment");
    }
    let mut both = Vec::new();
    snapshot.holds().paths(io, &mut |held| {
        let row = snapshot.pages().document(io, &held.content)?.unwrap_or_default();
        let drawn = snapshot.holds().pages(io, &held.content)?.and_then(|pages| pages.drawn);
        let others = row.refused_by.is_some_and(|by| drawn.is_none_or(|drawn| by != drawn.by.readers));
        let read_anew = row.owed > 0 || others;
        both.extend((texts.get(&held.path) == Some(&held.content) && !read_anew).then_some(held.path));
        Ok(true)
    })?;
    assert_eq!(both, Vec::<String>::new(), "{case}: held and entered");
    assert_pages_add_up(&rig.kit, case)
}

fn assert_every_reading_is_awaited(rig: &ReadingRig, case: &str) -> Tested {
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let Entered { texts } = entered(rig)?;
    let mut shown = HashSet::new();
    for content in texts.values() {
        shown.extend(snapshot.pages().records(io, content)?.iter().filter_map(|record| record.picture().copied()));
    }
    for number in 1..=PICTURES {
        let picture = hash_shown(&picture_of("all.aa", number)?);
        let kept = readings_of(snapshot.pages(), io, &PictureAsked { picture, readers: rig.model })?;
        let awaited = shown.contains(&picture) || lists(io, snapshot.holds(), &picture)?;
        assert!(kept.is_empty() || awaited, "{case}: picture {number} was kept and no document awaits it");
    }
    Ok(())
}

fn put(rig: &ReadingRig, name: &str, version: u64, shows: &[u32]) {
    let own = name.rsplit_once('/').map_or(name, |(_, own)| own);
    let pages = u32::try_from(shows.len()).unwrap_or(0);
    let numbers: Vec<u32> = (1..=pages).collect();
    let write = if name == HOLDER { nest } else { lay };
    write(&rig.converter, own, vec![scan(outer(&format!("cover {version} of {own}")), pages, &numbers)]);
    for (number, shown) in (1..).zip(shows) {
        rig.drawer.page(name, number, DrawLot::Like { file: "all.aa".to_owned(), number: *shown });
    }
    rig.kit.tree.put(name, &format!("version {version} of {name}"));
}

fn expected(version: u64, own: &str, shows: &[u32]) -> String {
    let pages: Vec<String> = shows.iter().map(|shown| format!("\n\n~ all.aa text {shown}")).collect();
    format!("cover {version} of {own}{}", pages.concat())
}

#[test]
fn a_kill_at_every_step_of_a_sync_leaves_each_document_held_or_entered_and_asks_no_stored_picture_again() -> Tested {
    let (mut held_after, mut entered_after) = (0, 0);
    for change in 0.. {
        let rig = reading_rig(1)?;
        rig.readable("all.aa", PICTURES)?;
        rig.kit.tree.put("plain.md", "a note about the ferry");
        put(&rig, "a.aa", 1, &[1, 2, 3]);
        put(&rig, "b.aa", 1, &[3, 4]);
        let last = pictured("all.aa", 4).map_err(|_damaged| "a picture of a page")?;
        let gone = WorkerFault::Unreachable("is gone".to_owned());
        rig.line.outliner.turn_away(gone, 1, move |page| page.pixels() == last.pixels());
        rig.kit.files.faults.crash_at(rig.kit.files.faults.changes().saturating_add(change));
        let whole = rig.read().is_ok();
        let rig = restarted(rig)?;
        let case = format!("a kill at change {change}");
        assert_each_document_stands_once(&rig, &case)?;
        assert_every_reading_is_awaited(&rig, &case)?;
        held_after += held(&rig)?.len();
        entered_after += entered(&rig)?.texts.len();
        rig.line.outliner.reach();
        let (stored, before) = (stored(&rig, "all.aa", 1..=PICTURES)?, asked(&rig).len());
        rig.read()?;
        let again: BTreeSet<String> = asked(&rig).into_iter().skip(before).collect();
        assert_eq!(again.intersection(&stored).count(), 0, "{case}: {stored:?} was read, {again:?} is asked");
        assert_eq!(text(&rig, "a.aa")?, expected(1, "a.aa", &[1, 2, 3]), "{case}");
        assert_eq!(text(&rig, "b.aa")?, expected(1, "b.aa", &[3, 4]), "{case}");
        assert_eq!(held(&rig)?, Vec::<String>::new(), "{case}");
        assert_each_document_stands_once(&rig, &format!("{case}, read on"))?;
        if whole {
            break;
        }
    }
    assert!(held_after > 0 && entered_after > 0, "{held_after} held, {entered_after} entered after the kills");
    Ok(())
}

fn random_lots(seeded: &mut Seeded, rig: &ReadingRig) -> Tested {
    for number in 1..=PICTURES {
        let text = whole(&format!("all.aa text {number}"));
        let lot = if seeded.below(3) == 0 { PageLot::EndsOnce(text) } else { PageLot::Read(text) };
        rig.lot("all.aa", number, lot)?;
    }
    Ok(())
}

type Expected = BTreeMap<&'static str, String>;

fn change_some(seeded: &mut Seeded, rig: &ReadingRig, version: u64, now: &mut Expected) {
    for name in NAMES {
        let turn = seeded.below(4);
        if turn == 0 && now.len() > 1 {
            now.remove(name);
            rig.kit.tree.remove(name);
        } else if turn == 1 || turn == 2 {
            let count = seeded.below(4).saturating_add(1);
            let mut draw = || u32::try_from(seeded.below(PICTURES.into()).saturating_add(1)).unwrap_or(1);
            let shows: Vec<u32> = (0..count).map(|_| draw()).collect();
            let own = name.rsplit_once('/').map_or(name, |(_, own)| own);
            put(rig, name, version, &shows);
            now.insert(name, expected(version, own, &shows));
        }
    }
}

#[test]
fn for_any_order_of_answers_endings_changes_and_kills_the_store_holds_each_document_once() -> Tested {
    let mut kills = 0_u32;
    for seed in 0..SEEDS {
        let mut seeded = Seeded::new(733 + seed);
        let mut rig = reading_rig(usize::try_from(1 + seeded.below(3))?)?;
        let mut now = Expected::new();
        for round in 0..ROUNDS {
            random_lots(&mut seeded, &rig)?;
            change_some(&mut seeded, &rig, seed * 100 + round, &mut now);
            if seeded.below(3) > 0 {
                let faults = &rig.kit.files.faults;
                faults.crash_at(faults.changes().saturating_add(seeded.below(60)));
            }
            let crashed = rig.read().is_err();
            kills += u32::from(crashed);
            rig = restarted(rig)?;
            let case = format!("seed {seed}, round {round}");
            assert_each_document_stands_once(&rig, &case)?;
        }
        random_lots(&mut seeded, &rig)?;
        if now.is_empty() {
            continue;
        }
        rig.read()?;
        let mut found = BTreeMap::new();
        for path in entered(&rig)?.texts.into_keys() {
            found.insert(path.clone(), text(&rig, &path)?);
        }
        let now: BTreeMap<String, String> = now.into_iter().map(|(name, text)| (name.to_owned(), text)).collect();
        assert_eq!((found, held(&rig)?), (now, Vec::new()), "seed {seed}");
    }
    assert!(kills > 5, "{kills} kills");
    Ok(())
}
