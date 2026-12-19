use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::disk::{Disk, SystemClock};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::source::Source;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn behaves(files: &dyn Files, root: &Path, soon: Deadline) -> Result<(), Failure> {
    let (one, two, absent) = (root.join("a/one"), root.join("b/two"), root.join("a/absent"));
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
    files.rename(&two, &root.join("a/two"))?;
    assert_eq!(files.list(&root.join("a"))?, ["one", "two"]);
    assert!(files.list(root)?.contains(&"a".to_owned()));
    assert_eq!(files.list(&root.join("nowhere"))?, Vec::<String>::new());
    files.settle(&root.join("a"))?;
    files.remove(&one)?;
    assert_eq!(files.list(&root.join("a"))?, ["two"]);
    Ok(())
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
    behaves(&Disk::new(Arc::clone(&clock)), folder.path(), soon)?;
    erases(&Disk::new(Arc::clone(&clock)), folder.path())?;
    let memory = Memory::from(Arc::clone(&clock));
    behaves(&memory, Path::new("root"), soon)?;
    erases(&memory, Path::new("root"))?;
    let late = Deadline::within(clock.as_ref(), Duration::ZERO);
    assert_eq!(memory.read(Path::new("root/a/two"), 0, 1, late), Err(Failure::Late("root/a/two".into())));
    assert_eq!(
        memory.link(Path::new("root/absent"), Path::new("root/new")),
        Err(Failure::Missing("root/absent".into()))
    );
    Ok(())
}

#[test]
fn a_tree_lists_and_reads_what_was_put_in() -> Tested {
    let tree = Tree::default();
    tree.put("a/one.md", "0123456789");
    tree.put("top.md", "t");
    let listing = tree.list("")?;
    assert_eq!((listing.folders, listing.files.len()), (vec!["a".to_owned()], 1));
    assert_eq!(tree.read("a/one.md", 2, 5)?, b"23456");
    assert_eq!(tree.read("a/one.md", 8, 50)?, b"89");
    assert_eq!(tree.read("a/one.md", 50, 5)?, b"");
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
