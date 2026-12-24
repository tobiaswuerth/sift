use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_convert::ConvertFault;
use sift_proto::readout::Readout;
use sift_store::catalog::Entry;
use sift_store::manifest::Manifest;
use sift_store::records::PagedDocument;
use sift_store::totals::PageTotals;
use sift_sync::merge::merges;
use sift_testkit::converter::{ConverterFake, nest, pass, stop_on, tell_last, turn_after};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;
use sift_testkit::tree::Leaf;

use crate::lossless::lines;
use crate::nested::{Tested, inner, outer, rig};
use crate::paged::{assert_pages_add_up, paged, scan};
use crate::refused::reopened;
use crate::unread_healing::give_up;

const SEEDS: u64 = 8;
const ROUNDS: u64 = 5;
const WRITES: u64 = 60;
const LATE: ConvertFault = ConvertFault::Late(Duration::from_secs(30));
const WORDS: [&str; 7] = ["granite", "basalt", "quartz", "slate", "marl", "tuff", "gneiss"];
const PATHS: [&str; 7] = ["a.jsonl", "a.jsonl#b.jsonl", "c.txt", "d/e.txt", "p.aa", "q.aa", "p.aa#r.aa"];
const UNREAD: [&str; 6] = ["a.jsonl", "c.txt", "p.aa", "p.aa#r.aa", "d", ""];
const INSIDE: [&str; 5] = ["one.md", "two#x.md", "three.md", "in/four.md", CUT];
const CUT: &str = "cut.md";

#[derive(Clone, Default)]
struct Pack {
    bytes: String,
    holds: Vec<Readout>,
    late: bool,
}

#[derive(Clone)]
struct Version {
    leaf: Option<Leaf>,
    pack: Pack,
}

struct World {
    seeded: Seeded,
    fake: Arc<ConverterFake>,
    now: BTreeMap<&'static str, Pack>,
    before: BTreeMap<&'static str, Version>,
}

impl World {
    fn text(&mut self) -> String {
        let words: Vec<&str> =
            (0..2).filter_map(|_| WORDS.get(usize::try_from(self.seeded.below(7)).ok()?)).copied().collect();
        words.join(" ")
    }

    fn write(&mut self, kit: &Kit, path: &'static str) {
        let count = usize::try_from(self.seeded.below(7)).unwrap_or(0);
        let kind = path.rsplit('.').next();
        if kind == Some("aa") {
            let pack = self.pack(count);
            kit.tree.put(path, &pack.bytes);
            self.place(path, pack);
        } else if kind == Some("jsonl") {
            let rows: Vec<String> = (0..count).map(|_| self.text()).collect();
            kit.tree.put(path, &lines(&rows.iter().map(String::as_str).collect::<Vec<&str>>()));
        } else {
            kit.tree.put(path, &self.text());
        }
    }

    fn pack(&mut self, count: usize) -> Pack {
        let late = self.seeded.below(4) == 0;
        let equal = self.now.values().find(|pack| !pack.bytes.is_empty()).cloned();
        if let Some(equal) = equal.filter(|_| self.seeded.below(2) == 0) {
            return Pack { late, ..equal };
        }
        let texts: Vec<Readout> = std::iter::once(outer(&self.text()))
            .chain(INSIDE.iter().take(count).map(|name| inner(name, &self.text())))
            .collect();
        let holds = texts.into_iter().map(|readout| self.scanned(readout)).collect();
        Pack { bytes: format!("bytes {}", self.seeded.draw()), holds, late }
    }

    fn scanned(&mut self, readout: Readout) -> Readout {
        let pages = u32::try_from(self.seeded.below(6)).unwrap_or(0);
        let waiting: Vec<u32> = (1..=pages).filter(|_| self.seeded.below(2) == 0).collect();
        if pages > 0 { scan(readout, pages, &waiting) } else { readout }
    }

    fn place(&mut self, path: &'static str, pack: Pack) {
        nest(&self.fake, path, pack.holds.clone());
        pass(&self.fake, path);
        if pack.late {
            stop_on(&self.fake, path, LATE);
        }
        self.now.insert(path, pack);
    }

    fn cut_off(&self) -> Vec<&'static str> {
        let packs = self.now.iter().filter(|(_, pack)| !pack.bytes.is_empty() && !pack.late);
        packs.map(|(path, _)| *path).collect()
    }

    fn change(&mut self, kit: &Kit) {
        for path in PATHS {
            let choice = self.seeded.below(8);
            if choice < 3 {
                continue;
            }
            let other = self.before.get(path).cloned().filter(|_| choice == 3);
            let pack = self.now.remove(path).unwrap_or_default();
            let leaf = kit.tree.exchange(path, other.as_ref().and_then(|version| version.leaf.clone()));
            self.before.insert(path, Version { leaf, pack });
            if let Some(version) = other {
                self.place(path, version.pack);
            } else if choice > 4 {
                self.write(kit, path);
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Standing {
    entries: Vec<Entry>,
    documents: u64,
    live: u32,
    totals: PageTotals,
    pages: BTreeMap<String, PagedDocument>,
    found: Vec<Vec<String>>,
    left: Vec<PathBuf>,
}

fn standing(kit: &Kit) -> Result<Standing, Box<dyn std::error::Error>> {
    kit.collection.files().clear()?;
    let snapshot = kit.collection.snapshot();
    let mut entries = Vec::new();
    snapshot.catalog().scan(kit.collection.working(), "", &mut |entry| {
        entries.push(entry);
        true
    })?;
    let mut found = Vec::new();
    for word in WORDS {
        let mut held = kit.found(word)?;
        held.sort_unstable();
        found.push(held);
    }
    let live = snapshot.parts().iter().map(|part| part.dead.rows().saturating_sub(part.dead.count())).sum();
    let named: Vec<PathBuf> =
        snapshot.manifest().names().iter().map(|name| kit.collection.folder().join(name)).collect();
    let left = kit.files.faults.paths().into_iter().filter(|path| !named.contains(path)).collect();
    let Manifest { documents, totals, .. } = *snapshot.manifest();
    Ok(Standing { entries, documents, live, totals, pages: paged(kit)?, found, left })
}

fn broken_off(world: &mut World, kit: Kit) -> Result<Kit, Box<dyn std::error::Error>> {
    let mut kit = kit;
    for _ in 0..world.seeded.below(3) {
        kit.files.faults.crash_at(kit.files.faults.changes().saturating_add(world.seeded.below(WRITES)));
        let whole = kit.synced(Duration::ZERO).is_ok();
        kit = reopened(&kit, &Arc::new(kit.files.faults.restarted()))?;
        if whole || world.seeded.below(2) == 0 {
            world.change(&kit);
        }
    }
    reopened(&kit, &Arc::new(kit.files.faults.restarted()))
}

fn hurt(world: &mut World, kit: &Kit) -> Tested {
    let segments = kit.collection.snapshot().manifest().segments.len();
    let choice = world.seeded.below(u64::try_from(segments)?.max(1).saturating_mul(2));
    let Some(place) = usize::try_from(choice).ok().filter(|place| *place < segments) else { return Ok(()) };
    give_up(kit, place)?;
    let unread = usize::try_from(world.seeded.below(u64::try_from(UNREAD.len())?))?;
    kit.tree.refuse(UNREAD.get(unread..=unread).unwrap_or_default());
    let listed = kit.synced(Duration::ZERO).is_ok();
    assert_eq!(listed, UNREAD.get(unread) != Some(&""));
    kit.tree.refuse(&[]);
    Ok(())
}

fn read_of(kit: &Kit, packs: &[&'static str]) -> Tested<Vec<Entry>> {
    let mut rows = Vec::new();
    kit.collection.snapshot().catalog().scan(kit.collection.working(), "", &mut |entry| {
        let of = |path: &str| *path == entry.path || entry.path.starts_with(&format!("{path}#"));
        let holder = PATHS.iter().filter(|path| of(path)).max_by_key(|path| path.len());
        if entry.state.content().is_some() && holder.is_some_and(|holder| packs.contains(holder)) {
            rows.push(entry);
        }
        true
    })?;
    Ok(rows)
}

fn assert_counts_add_up(kit: &Kit, drawn: &str) -> Tested {
    let documents = || kit.collection.snapshot().manifest().documents;
    let before = documents();
    let report = kit.synced(Duration::ZERO)?;
    assert_eq!(before.saturating_add(report.added), documents().saturating_add(report.removed), "{drawn}");
    assert_pages_add_up(kit, drawn)
}

fn assert_outage_costs_nothing(world: &World, kit: &Kit, drawn: &str) -> Tested {
    let packs = world.cut_off();
    for path in &packs {
        stop_on(&world.fake, path, ConvertFault::Unreachable("the convert worker could not be reached".to_owned()));
    }
    let before = read_of(kit, &packs)?;
    assert_counts_add_up(kit, drawn)?;
    let after = read_of(kit, &packs)?;
    assert_eq!(before, after, "{drawn}");
    for path in &packs {
        pass(&world.fake, path);
    }
    Ok(())
}

#[test]
fn after_any_changes_and_kills_a_store_holds_what_a_fresh_sync_of_the_folder_holds() -> Tested {
    for seed in 0..SEEDS {
        let (fake, mut kit) = rig()?;
        let seeded = Seeded::new(seed);
        let mut world = World { seeded, fake, now: BTreeMap::new(), before: BTreeMap::new() };
        stop_on(&world.fake, CUT, ConvertFault::Refused("holds more files than are read at once".to_owned()));
        if seed % 2 > 0 {
            tell_last(&world.fake);
        }
        for (round, files_a_turn) in (0..ROUNDS).zip((1..=3).cycle()) {
            turn_after(&world.fake, files_a_turn);
            world.change(&kit);
            kit = broken_off(&mut world, kit)?;
            let drawn = format!("seed {seed}, round {round}");
            assert_outage_costs_nothing(&world, &kit, &drawn)?;
            hurt(&mut world, &kit)?;
            assert_counts_add_up(&kit, &drawn)?;
            merges(&kit.collection)?;
            let fresh = reopened(&kit, &Arc::new(Memory::from(Arc::clone(&kit.clock))))?;
            turn_after(&world.fake, PATHS.len());
            fresh.sync()?;
            assert_eq!(standing(&kit)?, standing(&fresh)?, "{drawn}");
        }
    }
    Ok(())
}
