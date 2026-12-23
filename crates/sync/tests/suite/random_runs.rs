use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_proto::readout::Readout;
use sift_store::catalog::Entry;
use sift_sync::merge::merges;
use sift_testkit::converter::{ConverterFake, nest, turn_after};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;
use sift_testkit::tree::Leaf;

use crate::lossless::lines;
use crate::nested::{Tested, inner, outer, rig};
use crate::refused::reopened;

const SEEDS: u64 = 8;
const ROUNDS: u64 = 5;
const WRITES: u64 = 60;
const WORDS: [&str; 7] = ["granite", "basalt", "quartz", "slate", "marl", "tuff", "gneiss"];
const PATHS: [&str; 7] = ["a.jsonl", "a.jsonl#b.jsonl", "c.txt", "d/e.txt", "p.aa", "q.aa", "p.aa#r.aa"];
const INSIDE: [&str; 5] = ["one.md", "two#x.md", "three.md", "in/four.md", "five.md"];

#[derive(Clone)]
struct Version {
    leaf: Option<Leaf>,
    holds: Vec<Readout>,
}

struct World {
    seeded: Seeded,
    fake: Arc<ConverterFake>,
    now: BTreeMap<&'static str, Vec<Readout>>,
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
            let own = outer(&self.text());
            let within = INSIDE.iter().take(count).map(|name| inner(name, &self.text()));
            let holds: Vec<Readout> = std::iter::once(own).chain(within).collect();
            nest(&self.fake, path, holds.clone());
            self.now.insert(path, holds);
            kit.tree.put(path, &format!("bytes {}", self.seeded.draw()));
        } else if kind == Some("jsonl") {
            let rows: Vec<String> = (0..count).map(|_| self.text()).collect();
            kit.tree.put(path, &lines(&rows.iter().map(String::as_str).collect::<Vec<&str>>()));
        } else {
            kit.tree.put(path, &self.text());
        }
    }

    fn change(&mut self, kit: &Kit) {
        for path in PATHS {
            let choice = self.seeded.below(8);
            if choice < 3 {
                continue;
            }
            let other = self.before.get(path).cloned().filter(|_| choice == 3);
            let holds = self.now.get(path).cloned().unwrap_or_default();
            let leaf = kit.tree.exchange(path, other.as_ref().and_then(|version| version.leaf.clone()));
            self.before.insert(path, Version { leaf, holds });
            if let Some(version) = other {
                nest(&self.fake, path, version.holds.clone());
                self.now.insert(path, version.holds);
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
    Ok(Standing { entries, documents: snapshot.manifest().documents, live, found, left })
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

#[test]
fn after_any_changes_and_kills_a_store_holds_what_a_fresh_sync_of_the_folder_holds() -> Tested {
    for seed in 0..SEEDS {
        let (fake, mut kit) = rig()?;
        let seeded = Seeded::new(seed);
        let mut world = World { seeded, fake, now: BTreeMap::new(), before: BTreeMap::new() };
        for (round, files_a_turn) in (0..ROUNDS).zip((1..=3).cycle()) {
            turn_after(&world.fake, files_a_turn);
            world.change(&kit);
            kit = broken_off(&mut world, kit)?;
            kit.synced(Duration::ZERO)?;
            merges(&kit.collection)?;
            let fresh = reopened(&kit, &Arc::new(Memory::from(Arc::clone(&kit.clock))))?;
            turn_after(&world.fake, PATHS.len());
            fresh.sync()?;
            assert_eq!(standing(&kit)?, standing(&fresh)?, "seed {seed}, round {round}");
        }
    }
    Ok(())
}
