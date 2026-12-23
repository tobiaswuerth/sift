use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_convert::{Allotment, ConvertFault, Converter, ConverterKind};
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_proto::message::SkippedFile;
use sift_proto::readout::Readout;
use sift_sched::pool::Pool;
use sift_store::catalog::Entry;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_sync::{Plan, sync};
use sift_testkit::clock::until;
use sift_testkit::converter::{ConverterFake, nest};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::nested::{Tested, inner, outer, pack, refused, rig};
use crate::refused::reopened;
use crate::support::plan;

const MARKER: &str = "yy.aa";
const LAST: &str = "zz.aa";
const NOTE: &str = "pack.aa#note.md";
const LIMIT: Duration = Duration::from_secs(4);

pub(crate) struct Breaking {
    pub(crate) fake: Arc<ConverterFake>,
    pub(crate) files: Arc<Memory>,
    pub(crate) collection: Arc<Collection>,
    pub(crate) after: &'static str,
    pub(crate) at: &'static str,
}

fn holds(collection: &Collection, path: &str) -> bool {
    collection.snapshot().catalog().get(collection.working(), path).is_ok_and(|entry| entry.is_some())
}

impl Converter for Breaking {
    fn allotment(&self) -> Allotment {
        self.fake.allotment()
    }

    fn kind(&self, name: &str) -> Option<ConverterKind> {
        self.fake.kind(name)
    }

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        if name == self.at {
            let clock = SystemClock::default();
            let deadline = Deadline::within(&clock, LIMIT);
            until(|| holds(&self.collection, self.after) || deadline.passed(&clock));
            self.files.faults.crash_at(self.files.faults.changes());
        }
        self.fake.convert(name, bytes, skipped)
    }

    fn convert_file(
        &self,
        name: &str,
        _file: &Path,
        _size: u64,
        skipped: &[SkippedFile],
    ) -> Result<Vec<Readout>, ConvertFault> {
        self.fake.convert(name, Vec::new(), skipped)
    }
}

fn begun() -> Result<(Arc<ConverterFake>, Kit), Box<dyn std::error::Error>> {
    let (fake, kit) = rig()?;
    nest(&fake, "old.aa", vec![outer("slate marker")]);
    kit.tree.put("old.aa", "the bytes of the marker");
    Ok((fake, kit))
}

fn broken_off(fake: &Arc<ConverterFake>, kit: &Kit) -> Result<Kit, Box<dyn std::error::Error>> {
    kit.tree.touch("pack.aa");
    nest(fake, MARKER, vec![outer("slate marker")]);
    kit.tree.put(MARKER, "the bytes of the marker");
    kit.tree.put(LAST, "the bytes of the last");
    let (files, collection) = (Arc::clone(&kit.files), Arc::clone(&kit.collection));
    let breaking = Breaking { fake: Arc::clone(fake), files, collection, after: MARKER, at: LAST };
    let pool = Pool::start(1, Arc::clone(&kit.clock))?;
    let planned = Plan { converter: Some(Arc::new(breaking)), ..plan(1_000, Duration::from_millis(1)) };
    let ended = sync(&pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned);
    pool.close()?;
    let Err(_broken) = ended else { return Err("the sync was not broken off".into()) };
    let after = reopened(kit, &Arc::new(kit.files.faults.restarted()))?;
    assert_eq!((holds(&after.collection, MARKER), holds(&after.collection, LAST)), (true, false));
    after.sync()?;
    Ok(after)
}

#[test]
fn a_document_whose_address_healed_is_found_though_the_sync_that_read_it_was_broken_off() -> Tested {
    let (fake, kit) = begun()?;
    kit.tree.put(NOTE, "quartz file");
    pack(&fake, &kit, vec![outer("granite outer"), inner("note.md", "basalt note")]);
    kit.sync()?;
    kit.tree.remove(NOTE);
    assert_eq!(kit.sync()?.failures, 1);
    let after = broken_off(&fake, &kit)?;
    assert_eq!(after.found("basalt")?, ["kit/pack.aa#note.md:1-1"]);
    assert_eq!(after.sync()?.failures, 0);
    Ok(())
}

#[test]
fn a_document_that_became_readable_is_found_though_the_sync_that_read_it_was_broken_off() -> Tested {
    let (fake, kit) = begun()?;
    pack(&fake, &kit, vec![outer("granite outer"), refused("note.md", "the picture is damaged")]);
    assert_eq!(kit.sync()?.failures, 1);
    pack(&fake, &kit, vec![outer("granite outer"), inner("note.md", "basalt note")]);
    let after = broken_off(&fake, &kit)?;
    assert_eq!(after.found("basalt")?, ["kit/pack.aa#note.md:1-1"]);
    assert_eq!(after.sync()?.failures, 0);
    Ok(())
}

#[test]
fn a_document_whose_text_another_file_brings_too_is_found_though_the_sync_was_broken_off() -> Tested {
    let (fake, kit) = begun()?;
    pack(&fake, &kit, vec![outer("granite outer")]);
    kit.sync()?;
    nest(&fake, "both.aa", vec![outer("chalk outer"), inner("same.md", "basalt note")]);
    kit.tree.put("both.aa", "the bytes of the other");
    pack(&fake, &kit, vec![outer("granite outer"), inner("note.md", "basalt note")]);
    let after = broken_off(&fake, &kit)?;
    assert_eq!((holds(&after.collection, "both.aa#same.md"), holds(&after.collection, NOTE)), (true, true));
    Ok(())
}

fn assert_gone(answer: Vec<Readout>) -> Tested {
    let (fake, kit) = begun()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("note.md", "basalt note")]);
    kit.sync()?;
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#note.md:1-1"]);
    pack(&fake, &kit, answer);
    let after = broken_off(&fake, &kit)?;
    assert_eq!(after.found("basalt")?, Vec::<String>::new());
    assert!(!holds(&after.collection, NOTE));
    Ok(())
}

#[test]
fn a_document_that_left_its_file_is_gone_though_the_sync_that_saw_it_was_broken_off() -> Tested {
    assert_gone(vec![outer("granite outer")])
}

#[test]
fn the_documents_of_a_file_that_is_refused_now_are_gone_though_the_sync_was_broken_off() -> Tested {
    assert_gone(vec![refused("", "the archive is damaged")])
}

fn documents(kit: &Kit) -> Result<Vec<Entry>, Failure> {
    let mut held = Vec::new();
    kit.collection.snapshot().catalog().scan(kit.collection.working(), "", &mut |entry| {
        held.push(entry);
        true
    })?;
    Ok(held)
}

fn change_the_holders(fake: &ConverterFake, kit: &Kit) {
    pack(fake, kit, vec![outer("granite outer"), inner("note.md", "basalt note"), inner("kept.md", "quartz kept")]);
    nest(fake, "less.aa", vec![outer("chalk less"), inner("stays.md", "marl stays")]);
    nest(fake, "lost.aa", vec![refused("", "the archive is damaged")]);
    nest(fake, "more.aa", vec![outer("flint more"), inner("same.md", "basalt note"), inner("new.md", "gneiss new")]);
    for name in ["less.aa", "lost.aa", "more.aa"] {
        kit.tree.touch(name);
    }
}

#[test]
fn a_sync_of_changed_holders_killed_at_any_write_is_completed_by_the_next() -> Tested {
    let (fake, kit) = rig()?;
    pack(
        &fake,
        &kit,
        vec![outer("granite outer"), refused("note.md", "it is damaged"), inner("kept.md", "quartz kept")],
    );
    nest(&fake, "less.aa", vec![outer("chalk less"), inner("stays.md", "marl stays"), inner("goes.md", "tuff goes")]);
    nest(&fake, "lost.aa", vec![outer("shale lost"), inner("within.md", "loess within")]);
    nest(&fake, "more.aa", vec![outer("flint more"), inner("same.md", "ochre before")]);
    for name in ["less.aa", "lost.aa", "more.aa"] {
        kit.tree.put(name, &format!("the bytes of {name}"));
    }
    kit.sync()?;
    change_the_holders(&fake, &kit);
    let fresh = reopened(&kit, &Arc::new(Memory::from(Arc::clone(&kit.clock))))?;
    fresh.sync()?;
    let expected = documents(&fresh)?;
    let mut crash = 0;
    loop {
        let files = Arc::new(kit.files.faults.restarted());
        files.faults.crash_at(files.faults.changes().saturating_add(crash));
        drop(reopened(&kit, &files)?.synced(Duration::from_millis(1)));
        let after = reopened(&kit, &Arc::new(files.faults.restarted()))?;
        after.sync()?;
        assert_eq!(documents(&after)?, expected, "crash {crash}");
        if !files.faults.crashed() {
            break;
        }
        crash += 1;
    }
    assert!(crash > 5, "only {crash} writes were killed");
    Ok(())
}
