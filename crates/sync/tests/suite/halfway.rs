use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_convert::{Allotment, ConvertFault, Converter, ConverterKind};
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_proto::message::SkippedFile;
use sift_proto::readout::Readout;
use sift_sched::pool::Pool;
use sift_store::catalog::Entry;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_sync::{Plan, ROOMS, Report, sync, watched};
use sift_testkit::clock::until;
use sift_testkit::converter::{ConverterFake, nest};
use sift_testkit::kit::Kit;
use sift_testkit::latch::Latch;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::nested::{Tested, inner, outer, pack, refused, rig};
use crate::refused::reopened;
use crate::rig::{Hook, Rig};
use crate::support::plan;

const MARKER: &str = "yy.aa";
const LAST: &str = "zz.aa";
const NOTE: &str = "pack.aa#note.md";
const LIMIT: Duration = Duration::from_secs(4);
const ROUNDS: u64 = 5;

pub(crate) struct Halting {
    fake: Arc<ConverterFake>,
    halt: Box<dyn Fn(&str) + Send + Sync>,
}

fn holds(collection: &Collection, path: &str) -> bool {
    collection.snapshot().catalog().get(collection.working(), path).is_ok_and(|entry| entry.is_some())
}

fn until_in_time(met: impl Fn() -> bool) {
    let clock = SystemClock::default();
    let deadline = Deadline::within(&clock, LIMIT);
    until(|| met() || deadline.passed(&clock));
}

fn listed_in_time(collection: &Collection, file: &str) {
    until_in_time(|| holds(collection, file));
}

impl Converter for Halting {
    fn allotment(&self) -> Allotment {
        self.fake.allotment()
    }

    fn kind(&self, name: &str) -> Option<ConverterKind> {
        self.fake.kind(name)
    }

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        (self.halt)(name);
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

pub(crate) fn breaking(fake: &Arc<ConverterFake>, kit: &Kit, after: &'static str, at: &'static str) -> Halting {
    let (files, collection) = (Arc::clone(&kit.files), Arc::clone(&kit.collection));
    let halt = move |name: &str| {
        if name == at {
            listed_in_time(&collection, after);
            files.faults.crash_at(files.faults.changes());
        }
    };
    Halting { fake: Arc::clone(fake), halt: Box::new(halt) }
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
    let breaking = breaking(fake, kit, MARKER, LAST);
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

fn halted_at_the_first_text(rig: &Rig, fake: &Arc<ConverterFake>, late: &'static str, act: Hook) -> Plan {
    let written = Arc::new(Latch::default());
    let writing = Arc::clone(&written);
    let hook = move || {
        writing.release();
        act()
    };
    rig.files.arm(".text", 0, Box::new(hook));
    let halt = move |name: &str| assert!(name != late || !written.closed_after(LIMIT), "nothing was written");
    let halting: Arc<dyn Converter> = Arc::new(Halting { fake: Arc::clone(fake), halt: Box::new(halt) });
    Plan { converter: Some(halting), rooms: ROOMS, ..plan(1, Duration::from_millis(1)) }
}

fn two_files_that_share_a_text() -> Result<(Arc<Rig>, Arc<ConverterFake>), Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("aa", "alpha", 1);
    nest(&fake, "one.aa", vec![outer("chalk one"), inner("same.md", "basalt note")]);
    nest(&fake, "two.aa", vec![outer("granite two"), inner("note.md", "basalt note")]);
    rig.tree.put("one.aa", "the bytes of the first");
    rig.tree.put("two.aa", "the bytes of the second");
    Ok((rig, fake))
}

fn restarted(rig: &Rig, fake: Arc<ConverterFake>) -> Result<Kit, Box<dyn std::error::Error>> {
    rig.pool.close()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let mut after = Kit::over(Arc::new(rig.files.inner.faults.restarted()), Arc::clone(&rig.tree), clock)?;
    after.converter = Some(fake);
    Ok(after)
}

fn broken(ended: Result<Report, Failure>) -> Option<bool> {
    ended.err().map(|failure| failure.to_string().ends_with("the process crashed"))
}

fn paths(kit: &Kit) -> Result<Vec<String>, Failure> {
    Ok(documents(kit)?.into_iter().map(|entry| entry.path).collect())
}

#[test]
fn a_file_is_listed_while_a_text_it_shares_is_still_written_and_completed_after_a_break_at_that_moment() -> Tested {
    let (rig, fake) = two_files_that_share_a_text()?;
    let (files, collection) = (Arc::clone(&rig.files.inner), Arc::clone(&rig.collection));
    let act = move || {
        listed_in_time(&collection, "two.aa");
        files.faults.crash_at(files.faults.changes());
        Ok(())
    };
    let planned = halted_at_the_first_text(&rig, &fake, "two.aa", Box::new(act));
    let ended = sync(&rig.pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), planned);
    assert_eq!(broken(ended), Some(true));
    let after = restarted(&rig, fake)?;
    assert_eq!(paths(&after)?, ["two.aa"]);
    after.sync()?;
    assert_eq!(paths(&after)?, ["one.aa", "one.aa#same.md", "two.aa", "two.aa#note.md"]);
    assert_eq!(after.found("note")?.len(), 1);
    assert_eq!(after.sync()?.unchanged, 4);
    Ok(())
}

#[test]
fn a_file_listed_before_all_its_texts_are_written_is_entered_once_and_not_read_again_by_the_next_sync() -> Tested {
    let (rig, fake) = two_files_that_share_a_text()?;
    let (rounds, published) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let (heard, told, collection) = (Arc::clone(&rounds), Arc::clone(&published), Arc::clone(&rig.collection));
    let act = move || {
        listed_in_time(&collection, "two.aa");
        let after_some_rounds = || {
            let begun = heard.load(Ordering::SeqCst);
            until_in_time(|| heard.load(Ordering::SeqCst) > begun + ROUNDS);
            collection.snapshot().manifest().number
        };
        let before = after_some_rounds();
        told.store(after_some_rounds() - before, Ordering::SeqCst);
        Ok(())
    };
    let planned = halted_at_the_first_text(&rig, &fake, "two.aa", Box::new(act));
    let hear = |_| {
        rounds.fetch_add(1, Ordering::SeqCst);
    };
    let report = watched(&rig.pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), planned, &hear)?;
    assert_eq!((report.added, report.changed, fake.calls().len()), (4, 0, 2));
    assert_eq!(published.load(Ordering::SeqCst), 0);
    let after = restarted(&rig, Arc::clone(&fake))?;
    assert_eq!((after.sync()?.unchanged, fake.calls().len()), (4, 2));
    Ok(())
}

#[test]
fn a_document_removed_while_its_file_waits_for_the_text_of_a_copy_is_back_with_the_older_version_of_the_file() -> Tested
{
    let (rig, fake) = two_files_that_share_a_text()?;
    let older = vec![outer("granite two"), inner("gone.md", "quartz gone")];
    nest(&fake, "two.aa", older.clone());
    rig.tree.remove("one.aa");
    let converter: Option<Arc<dyn Converter>> = Some(Arc::<ConverterFake>::clone(&fake));
    let first = Plan { converter, ..plan(1, Duration::from_secs(60)) };
    assert_eq!(sync(&rig.pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), first)?.added, 2);
    let before = rig.tree.exchange("two.aa", None);
    for copy in ["one.aa", "two.aa"] {
        nest(&fake, copy, vec![outer("basalt note")]);
        rig.tree.put(copy, "the bytes of both");
    }
    let (files, collection) = (Arc::clone(&rig.files.inner), Arc::clone(&rig.collection));
    let act = move || {
        until_in_time(|| !holds(&collection, "two.aa#gone.md"));
        files.faults.crash_at(files.faults.changes());
        Ok(())
    };
    let planned = halted_at_the_first_text(&rig, &fake, "two.aa", Box::new(act));
    let ended = sync(&rig.pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), planned);
    assert_eq!(broken(ended), Some(true));
    rig.tree.exchange("two.aa", before);
    nest(&fake, "two.aa", older);
    let after = restarted(&rig, fake)?;
    assert_eq!(paths(&after)?, ["two.aa"]);
    after.sync()?;
    assert_eq!(paths(&after)?, ["one.aa", "two.aa", "two.aa#gone.md"]);
    assert_eq!(after.found("quartz")?, ["kit/two.aa#gone.md:1-1"]);
    Ok(())
}
