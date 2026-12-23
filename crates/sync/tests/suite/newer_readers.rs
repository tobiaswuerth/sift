use std::sync::Arc;
use std::time::Duration;

use sift_convert::Converter;
use sift_sched::pool::Pool;
use sift_store::catalog::State;
use sift_store::manifest::Conversion;
use sift_sync::{Plan, sync};
use sift_testkit::converter::{ConverterFake, change, nest};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::halfway::Breaking;
use crate::nested::{Tested, inner, outer, rig};
use crate::refused::reopened;
use crate::support::plan;

const NEWER: u64 = 2;

fn twins() -> Tested<(Arc<ConverterFake>, Kit)> {
    let (fake, kit) = rig()?;
    for name in ["one.aa", "two.aa"] {
        nest(&fake, name, vec![outer("granite outer"), inner("old.md", "basalt old")]);
        kit.tree.put(name, "the same bytes");
    }
    kit.sync()?;
    change(&fake, "aa", NEWER);
    for name in ["one.aa", "two.aa"] {
        nest(&fake, name, vec![outer("granite outer"), inner("new.md", "quartz new"), inner("old.md", "basalt old")]);
    }
    Ok((fake, kit))
}

fn whole(kit: &Kit, converter: Arc<dyn Converter>) -> Tested<bool> {
    let pool = Pool::start(2, Arc::clone(&kit.clock))?;
    let planned = Plan { converter: Some(converter), ..plan(1, Duration::ZERO) };
    let ended = sync(&pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned);
    pool.close()?;
    Ok(ended.is_ok())
}

fn assert_all_read(fake: &ConverterFake, kit: &Kit, names: &[&str]) -> Tested {
    for name in names {
        assert_eq!(kit.read(&format!("kit/{name}#new.md:1-1"), 4_000)?.text, "quartz new", "{name}");
    }
    let before = fake.calls().len();
    let again = kit.sync()?;
    assert_eq!((again.added, again.changed, again.removed, again.failures), (0, 0, 0, 0));
    assert_eq!(fake.calls().len(), before);
    Ok(())
}

#[test]
fn a_second_archive_that_could_not_be_read_under_a_newer_converter_is_read_by_the_next_sync() -> Tested {
    let (fake, kit) = twins()?;
    kit.tree.refuse(&["two.aa"]);
    assert_eq!(kit.sync()?.failures, 1);
    assert_eq!(kit.found("quartz")?, ["kit/one.aa#new.md:1-1"]);
    kit.tree.refuse(&[]);
    assert_eq!(kit.sync()?.failures, 0);
    assert_all_read(&fake, &kit, &["one.aa", "two.aa"])
}

#[test]
fn a_second_archive_is_read_by_a_newer_converter_though_the_sync_before_ended_after_the_first() -> Tested {
    let (fake, kit) = twins()?;
    let (files, collection) = (Arc::clone(&kit.files), Arc::clone(&kit.collection));
    let breaking = Breaking { fake: Arc::clone(&fake), files, collection, after: "one.aa#new.md", at: "two.aa" };
    assert!(!whole(&kit, Arc::new(breaking))?, "the sync was not stopped");
    let after = reopened(&kit, &Arc::new(kit.files.faults.restarted()))?;
    let held = |name: &str| after.read(&format!("kit/{name}#new.md:1-1"), 4_000).is_ok();
    assert_eq!((held("one.aa"), held("two.aa")), (true, false));
    after.sync()?;
    assert_all_read(&fake, &after, &["one.aa", "two.aa"])
}

#[test]
fn a_newer_converter_reads_one_archive_whole_wherever_the_sync_before_was_killed() -> Tested {
    let (fake, kit) = rig()?;
    nest(&fake, "one.aa", vec![outer("granite outer"), inner("old.md", "basalt old")]);
    kit.tree.put("one.aa", "the bytes of the pack");
    kit.sync()?;
    change(&fake, "aa", NEWER);
    nest(&fake, "one.aa", vec![outer("granite outer"), inner("new.md", "quartz new"), inner("old.md", "basalt old")]);
    let mut crash = 0;
    loop {
        let files = Arc::new(kit.files.faults.restarted());
        files.faults.crash_at(files.faults.changes().saturating_add(crash));
        let converter: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&fake);
        whole(&reopened(&kit, &files)?, converter)?;
        let after = reopened(&kit, &Arc::new(files.faults.restarted()))?;
        after.sync()?;
        assert_all_read(&fake, &after, &["one.aa"])?;
        if !files.faults.crashed() {
            break;
        }
        crash += 1;
    }
    assert!(crash > 5, "only {crash} writes were killed");
    Ok(())
}

#[test]
fn the_row_of_a_file_that_holds_others_says_which_converter_read_it_and_no_other_row_does() -> Tested {
    let (fake, kit) = rig()?;
    kit.tree.put("alone.bb", "slate");
    fake.supporting("bb", "beta", 7);
    nest(&fake, "one.aa", vec![outer("granite outer"), inner("old.md", "basalt old")]);
    kit.tree.put("one.aa", "the bytes of the pack");
    kit.sync()?;
    let converter = |path: &str| -> Tested<Option<Conversion>> {
        let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), path)?.ok_or("a row")?;
        Ok(if let State::Unfolded { converter, .. } = entry.state { Some(converter) } else { None })
    };
    assert_eq!(converter("one.aa")?, Some(Conversion { name: "alpha".to_owned(), version: 1 }));
    assert_eq!((converter("one.aa#old.md")?, converter("alone.bb")?), (None, None));
    Ok(())
}
