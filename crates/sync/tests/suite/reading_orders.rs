use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use sift_convert::ConvertFault;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_encode::WorkerFault;
use sift_index::collection::Collection;
use sift_store::files::Files;
use sift_sync::Report;
use sift_testkit::converter::{draw_as, lay, nest};
use sift_testkit::drawer::{DrawLot, reopen};
use sift_testkit::memory::Memory;
use sift_testkit::reader::{PageLot, pictured, reading_model, whole};
use sift_testkit::seeded::Seeded;
use sift_testkit::spaced::Spaced;
use sift_testkit::tree::Tree;

use crate::held_kills::{assert_each_document_stands_once, entered};
use crate::nested::{Tested, outer};
use crate::paged::scan;
use crate::reading_rig::{ReadingRig, asked, held, reading_rig, stored, text};
use crate::space::space;

const SEEDS: u64 = 24;
const FIRST_SEED: u64 = 7_330;
const ROUNDS: u64 = 8;
const MOST_LOOKS: usize = 5_000;
const PICTURES: u32 = 7;
const BLANK: u32 = 0;
const REFUSED: u32 = 7;
const NAMES: [&str; 5] = ["a.aa", "b.aa", "deep/c.bb", "deep/d.bb", "z.aa"];
const SPACE: u64 = 1 << 40;

#[derive(Clone)]
struct Laid {
    version: u64,
    shows: Vec<u32>,
}

type Laying = BTreeMap<&'static str, Laid>;

struct World {
    laid: Arc<Mutex<Laying>>,
    versions: u64,
    wholes: BTreeSet<String>,
}

fn small(seeded: &mut Seeded, bound: u32) -> u32 {
    u32::try_from(seeded.below(bound.into())).unwrap_or(0)
}

fn page(seeded: &mut Seeded) -> u32 {
    small(seeded, 4).saturating_add(1)
}

fn expected(laid: &Laid) -> String {
    let read = laid.shows.iter().filter(|shown| **shown != BLANK && **shown != REFUSED);
    let pages: Vec<String> = read.map(|shown| format!("\n\n~ all.aa text {shown}")).collect();
    format!("cover {}{}", laid.version, pages.concat())
}

fn put(rig: &ReadingRig, name: &str, laid: &Laid) {
    let own = name.rsplit_once('/').map_or(name, |(_, own)| own);
    let pages = u32::try_from(laid.shows.len()).unwrap_or(0);
    let numbers: Vec<u32> = (1..=pages).collect();
    let write = if name.contains('/') { nest } else { lay };
    write(&rig.converter, own, vec![scan(outer(&format!("cover {}", laid.version)), pages, &numbers)]);
    for (number, shown) in (1..).zip(&laid.shows) {
        let like = DrawLot::Like { file: "all.aa".to_owned(), number: *shown };
        rig.drawer.page(name, number, if *shown == BLANK { DrawLot::Blank } else { like });
    }
    rig.kit.tree.put(name, &format!("version {}", laid.version));
}

impl World {
    fn any(seeded: &mut Seeded) -> &'static str {
        let place = usize::try_from(seeded.below(5)).unwrap_or(0);
        NAMES.get(place).copied().unwrap_or("a.aa")
    }

    fn lay(&mut self, rig: &ReadingRig, name: &'static str, laid: Option<Laid>) {
        if let Some(laid) = laid {
            put(rig, name, &laid);
            self.wholes.insert(expected(&laid));
            locked(&self.laid).insert(name, laid);
        }
    }

    fn change(&mut self, seeded: &mut Seeded, rig: &ReadingRig) {
        for name in NAMES {
            let turn = seeded.below(6);
            if turn < 2 {
                self.versions = self.versions.saturating_add(1);
                let shows = (0..=small(seeded, 4)).map(|_| small(seeded, PICTURES.saturating_add(1))).collect();
                self.lay(rig, name, Some(Laid { version: self.versions, shows }));
            } else if turn == 2 {
                rig.kit.tree.remove(name);
                locked(&self.laid).remove(name);
            } else if turn == 3 {
                let twin = locked(&self.laid).get(Self::any(seeded)).cloned();
                self.lay(rig, name, twin);
            }
        }
    }

    fn change_during(&self, seeded: &mut Seeded, rig: &ReadingRig) {
        for _ in 0..seeded.below(4) {
            let (at, name, turn) = (Self::any(seeded), Self::any(seeded), seeded.below(3));
            let (tree, laid) = (Arc::clone(&rig.kit.tree), Arc::clone(&self.laid));
            rig.drawer.at_page(at, page(seeded), Box::new(move || change_now(&tree, &laid, name, turn)));
        }
    }
}

fn change_now(tree: &Tree, laid: &Mutex<Laying>, name: &str, turn: u64) {
    let mut laid = locked(laid);
    match (turn, laid.get(name).map(|laid| laid.version)) {
        (0, _) => {
            tree.remove(name);
            laid.remove(name);
        }
        (1, Some(version)) => tree.put(name, &format!("other bytes of version {version}")),
        _ => tree.touch(name),
    }
}

fn random_lots(seeded: &mut Seeded, rig: &ReadingRig) -> Tested {
    for number in 1..=PICTURES {
        let text = whole(&format!("all.aa text {number}"));
        let lot = if seeded.below(4) == 0 { PageLot::EndsOnce(text) } else { PageLot::Read(text) };
        rig.lot("all.aa", number, if number == REFUSED { PageLot::Refused } else { lot })?;
    }
    Ok(())
}

fn on_a_measured_disk(rig: ReadingRig, files: &Arc<Memory>) -> Tested<ReadingRig> {
    let storage: Arc<dyn Files> = Arc::new(Spaced { inner: Arc::clone(files) });
    let mut kit = rig.kit.again(files)?;
    let folder = PathBuf::from(kit.collection.folder());
    kit.collection = Arc::new(Collection::open(storage, Arc::clone(&kit.clock), &folder, kit.pool.spare())?);
    kit.converter.clone_from(&rig.kit.converter);
    space(&kit, SPACE);
    Ok(ReadingRig { kit, ..rig })
}

fn disturb(seeded: &mut Seeded, rig: &mut ReadingRig) -> Tested {
    match seeded.below(9) {
        0 => {
            let number = page(seeded);
            let lost = pictured("all.aa", number).map_err(|_damaged| "a picture of a page")?;
            let gone = WorkerFault::Unreachable("is gone".to_owned());
            rig.line.outliner.turn_away(gone, 1, move |page| page.pixels() == lost.pixels());
        }
        1 => rig.drawer.close(ConvertFault::Unreachable("sift-convert was not found".to_owned())),
        2 => {
            let line = Arc::clone(&rig.line);
            let recall = move || line.recall().begin("a sync was asked for");
            rig.drawer.at_page(World::any(seeded), page(seeded), Box::new(recall));
        }
        3 => space(&rig.kit, 0),
        4 => {
            let other = ContentHash::of(b"another reading model");
            rig.model = if rig.model == other { reading_model() } else { other };
        }
        5 => draw_as(&rig.converter, seeded.below(3).saturating_add(1)),
        _ => {
            let faults = &rig.kit.files.faults;
            faults.crash_at(faults.changes().saturating_add(seeded.below(90)));
        }
    }
    Ok(())
}

fn calm(rig: &ReadingRig) {
    rig.line.outliner.reach();
    reopen(&rig.drawer);
    rig.line.recall().end();
    space(&rig.kit, SPACE);
}

fn names(rig: &ReadingRig) -> Tested<BTreeSet<String>> {
    Ok(entered(rig)?.texts.into_keys().collect())
}

fn assert_nothing_is_lost(rig: &ReadingRig, world: &World, report: &Report, case: &str) -> Tested {
    let (entered, held) = (names(rig)?, held(rig)?);
    let without_room = report.reading.without_room.clone().map_or_default(|short| short.named);
    let failed: Vec<&String> = report.failed.iter().map(|file| &file.path).collect();
    for name in locked(&world.laid).keys().map(|name| (*name).to_owned()) {
        let stands =
            entered.contains(&name) || held.contains(&name) || without_room.iter().any(|file| file.path == name);
        assert!(stands || failed.contains(&&name), "{case}: {name} is neither entered nor held nor told: {report:?}");
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Readers {
    Set,
    NotSet,
}

struct Synced {
    crashed: bool,
    report: Option<Report>,
    rig: ReadingRig,
}

fn texts_entered(rig: &ReadingRig) -> Tested<BTreeMap<String, String>> {
    names(rig)?.into_iter().map(|name| Ok((name.clone(), text(rig, &name)?))).collect()
}

fn assert_the_older_version_answers(
    rig: &ReadingRig,
    world: &World,
    earlier: &BTreeMap<String, String>,
    readers: Readers,
    case: &str,
) -> Tested {
    let now = texts_entered(rig)?;
    for (name, laid) in locked(&world.laid).iter() {
        let (shown, before) = (now.get(*name), earlier.get(*name));
        assert!(shown.is_some() || before.is_none(), "{case}: the older version of {name} answers no more");
        let cover = |text: &String| text.lines().next().map(str::to_owned);
        let older = |text: &String| world.wholes.contains(text) && before.and_then(cover) == cover(text);
        let whole = shown.is_none_or(|text| Some(text) == before || *text == expected(laid) || older(text));
        assert!(
            whole || readers == Readers::NotSet,
            "{case}: {name} is neither the older version nor whole: {shown:?}"
        );
    }
    Ok(())
}

fn synced(rig: ReadingRig, world: &World, readers: Readers, case: &str) -> Tested<Synced> {
    let (before, read, older) = (asked(&rig).len(), stored(&rig, "all.aa", 1..=PICTURES)?, texts_entered(&rig)?);
    rig.looks.store(0, Ordering::SeqCst);
    let report = if readers == Readers::Set { rig.read() } else { rig.kit.sync().map_err(Into::into) };
    let again: BTreeSet<String> = asked(&rig).into_iter().skip(before).collect();
    assert_eq!(again.intersection(&read).count(), 0, "{case}: {read:?} was read, {again:?} is asked");
    let crashed = rig.kit.files.faults.crashed();
    if let Ok(report) = &report {
        assert_nothing_is_lost(&rig, world, report, case)?;
    } else {
        let bared = locked(&world.laid).is_empty();
        let why = report.as_ref().err().map(ToString::to_string);
        assert!(crashed || bared, "{case}: {why:?}");
    }
    let files = Arc::new(rig.kit.files.faults.restarted());
    let rig = on_a_measured_disk(rig, &files)?;
    assert_the_older_version_answers(&rig, world, &older, readers, case)?;
    assert_each_document_stands_once(&rig, case)?;
    Ok(Synced { crashed, report: report.ok(), rig })
}

fn assert_any_order_ends_whole(seed: u64) -> Tested<u32> {
    let mut seeded = Seeded::new(seed);
    let rig = reading_rig(usize::try_from(seeded.below(3).saturating_add(1))?)?;
    let files = Arc::clone(&rig.kit.files);
    let side_by_side = usize::try_from(seeded.below(2).saturating_add(1))?;
    let mut rig = ReadingRig { side_by_side, most_looks: MOST_LOOKS, ..on_a_measured_disk(rig, &files)? };
    let (mut world, mut crashes) = (World { laid: Arc::default(), versions: 0, wholes: BTreeSet::new() }, 0_u32);
    for round in 0..ROUNDS {
        random_lots(&mut seeded, &rig)?;
        world.change(&mut seeded, &rig);
        world.change_during(&mut seeded, &rig);
        disturb(&mut seeded, &mut rig)?;
        let readers = if seeded.below(6) > 0 { Readers::Set } else { Readers::NotSet };
        let done = synced(rig, &world, readers, &format!("seed {seed}, round {round}"))?;
        crashes = crashes.saturating_add(u32::from(done.crashed));
        rig = done.rig;
        calm(&rig);
    }
    if locked(&world.laid).is_empty() {
        return Ok(crashes);
    }
    random_lots(&mut seeded, &rig)?;
    for name in NAMES {
        (1..=4).for_each(|number| rig.drawer.at_page(name, number, Box::new(|| {})));
    }
    let Synced { rig, report, .. } = synced(rig, &world, Readers::Set, &format!("seed {seed}, at last"))?;
    let mut found = BTreeMap::new();
    for path in names(&rig)? {
        found.insert(path.clone(), text(&rig, &path)?);
    }
    let laid = locked(&world.laid);
    let wanted = laid.iter().map(|(name, laid)| ((*name).to_owned(), expected(laid))).collect();
    assert_eq!((found, held(&rig)?), (wanted, Vec::new()), "seed {seed}: {report:?}");
    drop(laid);
    Ok(crashes)
}

#[test]
fn for_any_order_of_answers_changes_and_troubles_each_document_ends_whole_and_no_picture_is_read_twice() -> Tested {
    let mut crashes = 0;
    for seed in FIRST_SEED..FIRST_SEED + SEEDS {
        crashes += assert_any_order_ends_whole(seed)?;
    }
    assert!(crashes > 0, "no sync was killed");
    Ok(())
}
