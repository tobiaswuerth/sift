use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Files, Space};
use sift_sync::source::Source;
use sift_testkit::latch::Latch;
use sift_testkit::memory::{Memory, date, largest_write, refuse_a_removal, refuse_a_write};
use sift_testkit::spaced::Spaced;
use sift_testkit::tree::Tree;
use sift_testkit::withheld::Withheld;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn behaves(files: &dyn Files, root: &Path, soon: Deadline) -> Result<(), Failure> {
    let (one, two, absent) = (root.join("a/one"), root.join("b/two"), root.join("a/absent"));
    assert!(files.free(root)? > 0);
    files.write(&one, b"0123456789")?;
    assert_eq!(files.write(&one, b"again"), Err(Failure::Exists(one.clone())));
    assert_eq!(files.length(&one)?, 10);
    assert_eq!(files.read(&one, 2, 5, soon)?, b"23456");
    assert_eq!(files.read(&one, 8, 5, soon), Err(Failure::Damaged(one.clone())));
    assert_eq!(files.length(&absent), Err(Failure::Missing(absent.clone())));
    assert_eq!(files.read(&absent, 0, 1, soon), Err(Failure::Missing(absent.clone())));
    assert_eq!(files.rename(&absent, &two), Err(Failure::Missing(absent.clone())));
    assert_eq!(files.remove(&absent), Err(Failure::Missing(absent.clone())));
    files.link(&one, &two)?;
    assert_eq!(files.link(&one, &two), Err(Failure::Exists(two.clone())));
    assert_eq!(files.read(&two, 0, 10, soon)?, b"0123456789");
    moved(files, root, &one, &two)?;
    Ok(())
}

fn moved(files: &dyn Files, root: &Path, one: &Path, two: &Path) -> Result<(), Failure> {
    files.rename(two, &root.join("a/two"))?;
    assert_eq!(files.list(&root.join("a"))?, ["one", "two"]);
    assert!(files.list(root)?.contains(&"a".to_owned()));
    assert_eq!(files.list(&root.join("nowhere"))?, Vec::<String>::new());
    files.settle(&root.join("a"))?;
    files.remove(one)?;
    assert_eq!(files.list(&root.join("a"))?, ["two"]);
    Ok(())
}

fn dated(files: &dyn Files, root: &Path, date: &dyn Fn(&Path)) -> Result<(), Failure> {
    let (one, two) = (root.join("d/one"), root.join("d/two"));
    assert_eq!(files.changed(&one), Err(Failure::Missing(one.clone())));
    files.write(&one, b"0123456789")?;
    let new = files.changed(&one)?;
    date(&one);
    assert_ne!(new, 5_000_000_000);
    assert_eq!(files.changed(&one)?, 5_000_000_000);
    files.rename(&one, &two)?;
    assert_eq!(files.changed(&two)?, 5_000_000_000);
    files.write(&one, b"0123456789")?;
    assert_ne!(files.changed(&one)?, 5_000_000_000);
    let linked = root.join("d/linked");
    files.link(&two, &linked)?;
    assert_eq!(files.changed(&linked)?, 5_000_000_000);
    let drafted = root.join("d/drafted");
    let mut draft = files.create(&drafted)?;
    date(&drafted);
    draft.append(b"more")?;
    draft.seal()?;
    assert_ne!(files.changed(&drafted)?, 5_000_000_000);
    files.remove(&linked)?;
    assert_eq!(files.changed(&linked), Err(Failure::Missing(linked)));
    files.erase(&root.join("d"))
}

fn erases(files: &dyn Files, root: &Path) -> Result<(), Failure> {
    files.write(&root.join("c/x"), b"x")?;
    files.write(&root.join("c/d/y"), b"y")?;
    files.erase(&root.join("c"))?;
    assert_eq!(files.list(&root.join("c"))?, Vec::<String>::new());
    files.erase(&root.join("c"))?;
    assert_eq!(files.list(&root.join("a"))?, ["two"]);
    Ok(())
}

#[test]
fn the_files_in_memory_behave_like_the_files_on_disk() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let soon = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let folder = tempfile::tempdir()?;
    behaves(&Disk::from(Arc::clone(&clock)), folder.path(), soon)?;
    erases(&Disk::from(Arc::clone(&clock)), folder.path())?;
    let memory = Memory::from(Arc::clone(&clock));
    behaves(&memory, Path::new("root"), soon)?;
    erases(&memory, Path::new("root"))?;
    let spaced = Spaced { inner: Arc::new(Memory::from(Arc::clone(&clock))) };
    behaves(&spaced, Path::new("root"), soon)?;
    erases(&spaced, Path::new("root"))?;
    let (inner, waiting) = (Arc::new(Memory::from(Arc::clone(&clock))), AtomicUsize::default());
    let withheld = Withheld { inner, name: "kept", waiting, given: Latch::default() };
    withheld.given.release();
    behaves(&withheld, Path::new("root"), soon)?;
    erases(&withheld, Path::new("root"))?;
    assert_eq!(withheld.length(Path::new("root/kept")), Err(Failure::Missing("root/kept".into())));
    assert_eq!(withheld.waiting.load(Ordering::SeqCst), 1);
    let late = Deadline::within(clock.as_ref(), Duration::ZERO);
    assert_eq!(memory.read(Path::new("root/a/two"), 0, 1, late), Err(Failure::Late("root/a/two".into())));
    assert_eq!(
        memory.link(Path::new("root/absent"), Path::new("root/new")),
        Err(Failure::Missing("root/absent".into()))
    );
    Ok(())
}

#[test]
fn a_file_has_the_time_it_was_written_at_until_it_is_given_another_and_keeps_it_when_moved() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let (folder, at) = (tempfile::tempdir()?, Duration::from_secs(5));
    let on_disk = |file: &Path| {
        let opened = std::fs::File::options().write(true).open(file);
        let set = opened.and_then(|opened| opened.set_modified(std::time::UNIX_EPOCH + at));
        assert_eq!(set.map_err(|error| error.kind()), Ok(()));
    };
    dated(&Disk::from(Arc::clone(&clock)), folder.path(), &on_disk)?;
    let memory = Arc::new(Memory::from(clock));
    let faked = |file: &Path| date(&memory.faults, file, at);
    dated(memory.as_ref(), Path::new("root"), &faked)?;
    dated(&Spaced { inner: Arc::clone(&memory) }, Path::new("root"), &faked)?;
    let withheld =
        Withheld { inner: Arc::clone(&memory), name: "kept", waiting: AtomicUsize::default(), given: Latch::default() };
    dated(&withheld, Path::new("root"), &faked)?;
    memory.write(Path::new("root/last"), b"kept")?;
    faked(Path::new("root/last"));
    assert_eq!(memory.faults.restarted().changed(Path::new("root/last"))?, 5_000_000_000);
    Ok(())
}

#[test]
fn a_tree_lists_and_reads_what_was_put_in() -> Tested {
    let tree = Tree::default();
    tree.put("a/one.md", "0123456789");
    tree.put("top.md", "t");
    let listing = tree.list("")?;
    assert_eq!((listing.folders, listing.files.len()), (vec!["a".to_owned()], 1));
    assert_eq!(tree.read("a/one.md", 2, 5)?.bytes, b"23456");
    assert_eq!(tree.read("a/one.md", 8, 50)?.bytes, b"89");
    assert_eq!(tree.read("a/one.md", 50, 5)?.bytes, b"");
    assert_eq!(tree.read("absent.md", 0, 5), Err(Failure::Missing("absent.md".into())));
    assert_eq!(tree.reads(), 4);
    Ok(())
}

#[test]
fn a_change_the_files_refuse_fails_once_and_leaves_the_file_as_it_was() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let soon = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let memory = Memory::from(clock);
    let (from, to) = (Path::new("root/a"), Path::new("root/b"));
    memory.write(from, b"kept")?;
    memory.faults.refuse_at(1);
    let refused = Failure::Refused { path: from.to_owned(), reason: "the fake files refused this write".to_owned() };
    assert_eq!(memory.rename(from, to), Err(refused));
    assert_eq!(memory.read(from, 0, 4, soon)?, b"kept");
    assert_eq!(memory.length(to), Err(Failure::Missing(to.to_owned())));
    memory.rename(from, to)?;
    assert_eq!(memory.read(to, 0, 4, soon)?, b"kept");
    assert_eq!(memory.faults.changes(), 3);
    Ok(())
}

#[test]
fn a_write_refused_by_its_name_lets_every_other_change_through_and_comes_once() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Memory::from(clock);
    let (named, other) = (Path::new("root/pages-1"), Path::new("root/seg-1"));
    refuse_a_write(&memory.faults, "pages-");
    refuse_a_removal(&memory.faults, "seg-", Failure::Missing(other.to_owned()));
    memory.write(other, b"kept")?;
    let refused = Failure::Refused { path: named.to_owned(), reason: "the fake files refused this write".to_owned() };
    assert_eq!(memory.create(named).err(), Some(refused));
    memory.write(named, b"new")?;
    assert_eq!(memory.remove(other), Err(Failure::Missing(other.to_owned())));
    memory.remove(other)?;
    assert_eq!(memory.faults.paths(), [named]);
    Ok(())
}

#[test]
fn a_fault_set_for_a_change_that_is_past_by_then_comes_with_the_next() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Memory::from(clock);
    let path = Path::new("root/last");
    for name in ["root/a", "root/b", "root/c"] {
        memory.write(Path::new(name), b"kept")?;
    }
    let failed = |reason: &str| Err(Failure::Refused { path: path.to_owned(), reason: reason.to_owned() });
    memory.faults.refuse_at(1);
    assert_eq!(memory.write(path, b"new"), failed("the fake files refused this write"));
    memory.write(Path::new("root/d"), b"kept")?;
    memory.faults.crash_at(1);
    assert_eq!(memory.write(path, b"new"), failed("the process crashed"));
    assert!(memory.faults.crashed());
    Ok(())
}

#[test]
fn the_files_in_memory_tell_the_largest_single_write_since_they_started() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Memory::from(clock);
    assert_eq!(largest_write(&memory.faults), 0);
    memory.write(Path::new("root/whole"), b"12345")?;
    assert_eq!(largest_write(&memory.faults), 5);
    let mut draft = memory.create(Path::new("root/grown"))?;
    for piece in [&b"123"[..], b"1234567", b"12"] {
        draft.append(piece)?;
    }
    assert_eq!(largest_write(&memory.faults), 7);
    memory.write(Path::new("root/larger"), b"123456789")?;
    assert_eq!(largest_write(&memory.faults), 9);
    assert_eq!(largest_write(&memory.faults.restarted().faults), 0);
    Ok(())
}

#[test]
fn a_restart_that_loses_what_was_not_settled_keeps_only_settled_names_and_bytes() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let soon = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let memory = Memory::from(clock);
    memory.faults.lose_unsettled_on_restart();
    let (kept, grown, moved, fresh) =
        (Path::new("root/kept"), Path::new("root/grown"), Path::new("root/moved"), Path::new("root/fresh"));
    memory.write(kept, b"kept")?;
    let mut draft = memory.create(grown)?;
    draft.append(b"before")?;
    memory.write(moved, b"moved")?;
    memory.settle(Path::new("root"))?;
    draft.append(b"after")?;
    memory.rename(moved, Path::new("root/renamed"))?;
    memory.write(fresh, b"fresh")?;
    memory.write(Path::new("root/deep/inner"), b"inner")?;
    memory.settle(Path::new("root/deep"))?;
    assert_eq!(memory.faults.restarted().faults.paths(), [Path::new("root/deep/inner"), grown, kept, moved]);
    let restarted = memory.faults.restarted();
    assert_eq!(restarted.read(grown, 0, 6, soon)?, b"before");
    assert_eq!(restarted.length(grown)?, 6);
    assert_eq!(restarted.read(moved, 0, 5, soon)?, b"moved");
    restarted.write(fresh, b"again")?;
    restarted.settle(Path::new("root"))?;
    assert_eq!(restarted.faults.restarted().read(fresh, 0, 5, soon)?, b"again");
    Ok(())
}

#[test]
fn a_file_settled_by_its_own_name_outlives_a_restart_that_loses_the_one_beside_it() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Memory::from(clock);
    memory.faults.lose_unsettled_on_restart();
    let kept = Path::new("root/kept");
    memory.write(kept, b"kept")?;
    memory.write(Path::new("root/lost"), b"lost")?;
    memory.settle(kept)?;
    assert_eq!(memory.faults.restarted().faults.paths(), [kept]);
    Ok(())
}

#[test]
fn a_restart_keeps_everything_unless_told_to_lose_what_was_not_settled() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Memory::from(clock);
    memory.write(Path::new("root/one"), b"one")?;
    assert_eq!(memory.faults.restarted().faults.paths(), [Path::new("root/one")]);
    Ok(())
}

#[test]
fn a_settled_removal_is_lost_only_until_its_folder_is_settled() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Memory::from(clock);
    memory.faults.lose_unsettled_on_restart();
    let (one, two) = (Path::new("root/one"), Path::new("root/two"));
    memory.write(one, b"one")?;
    memory.write(two, b"two")?;
    memory.settle(Path::new("root"))?;
    memory.remove(one)?;
    assert_eq!(memory.faults.restarted().faults.paths(), [one, two]);
    memory.settle(Path::new("root"))?;
    assert_eq!(memory.faults.restarted().faults.paths(), [two]);
    Ok(())
}
