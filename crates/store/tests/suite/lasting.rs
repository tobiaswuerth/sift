use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use sift_core::num::{far, wide};
use sift_core::time::{Clock, Deadline};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Files, Space};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn disk() -> Disk {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    Disk::from(clock)
}

fn kept(disk: &Disk, path: &Path, range: Range<u64>, deadline: Deadline) -> Result<Vec<u8>, Failure> {
    let open = disk.kept().ok_or_else(|| Failure::Missing("a kept handle".into()))?;
    open.read(path, range.start, range.end.saturating_sub(range.start), deadline)
}

fn lasting(disk: &Disk, path: &Path, length: u64) -> Result<Vec<u8>, Failure> {
    kept(disk, path, 0..length, Deadline::never())
}

#[test]
fn a_file_whose_handle_is_kept_is_renamed_and_removed_and_its_name_is_free_at_once() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let (draft, placed) = (folder.path().join("tmp/one.lex"), folder.path().join("seg/one.lex"));
    disk.write(&draft, b"first")?;
    assert_eq!(lasting(&disk, &draft, 5)?, b"first");
    disk.rename(&draft, &placed)?;
    assert_eq!(lasting(&disk, &draft, 5), Err(Failure::Missing(draft.clone())));
    assert_eq!(lasting(&disk, &placed, 5)?, b"first");
    disk.remove(&placed)?;
    assert_eq!(disk.list(&folder.path().join("seg"))?, Vec::<String>::new());
    assert_eq!(lasting(&disk, &placed, 5), Err(Failure::Missing(placed.clone())));
    disk.write(&placed, b"other")?;
    assert_eq!(lasting(&disk, &placed, 5)?, b"other");
    Ok(())
}

#[test]
fn a_file_put_in_the_place_of_one_whose_handle_is_kept_is_the_one_read() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let (draft, placed) = (folder.path().join("draft"), folder.path().join("placed"));
    disk.write(&placed, b"old")?;
    assert_eq!(lasting(&disk, &placed, 3)?, b"old");
    disk.write(&draft, b"new")?;
    disk.rename(&draft, &placed)?;
    assert_eq!(lasting(&disk, &placed, 3)?, b"new");
    Ok(())
}

#[test]
fn a_folder_that_holds_a_file_whose_handle_is_kept_is_renamed_and_erased() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let (stage, place) = (folder.path().join("stage"), folder.path().join("place"));
    disk.write(&stage.join("deep/one"), b"held")?;
    assert_eq!(lasting(&disk, &stage.join("deep/one"), 4)?, b"held");
    disk.rename(&stage, &place)?;
    assert_eq!(lasting(&disk, &place.join("deep/one"), 4)?, b"held");
    disk.erase(&place)?;
    assert_eq!((stage.exists(), place.exists()), (false, false));
    Ok(())
}

#[test]
fn a_file_is_renamed_and_removed_while_a_reader_has_it_open() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let (draft, placed) = (folder.path().join("draft"), folder.path().join("placed"));
    disk.write(&draft, b"held")?;
    let reader = File::open(&draft)?;
    disk.rename(&draft, &placed)?;
    disk.remove(&placed)?;
    assert_eq!(reader.metadata()?.len(), 4);
    drop(reader);
    assert_eq!(disk.length(&placed), Err(Failure::Missing(placed)));
    Ok(())
}

#[test]
fn a_lasting_read_returns_what_a_plain_read_returns_wherever_it_begins_and_ends() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let path = folder.path().join("one");
    let mut seeded = Seeded::new(71);
    let held: Vec<u8> = (0..20_000).map(|place| u8::try_from(place % 251).unwrap_or(0)).collect();
    disk.write(&path, &held)?;
    let ends = [(0, 0), (0, 20_000), (19_999, 1), (20_000, 0), (20_000, 1), (19_999, 2), (0, u64::MAX)];
    let drawn = (0..200).map(|_| (seeded.below(20_500), seeded.below(9_000)));
    for (from, length) in ends.into_iter().chain(drawn) {
        let read = kept(&disk, &path, from..from.saturating_add(length), Deadline::never());
        assert_eq!(read, disk.read(&path, from, length, Deadline::never()), "{length} from {from}");
        let within = far(from)..far(from.saturating_add(length));
        let expected = held.get(within).map(<[u8]>::to_vec).ok_or_else(|| Failure::Damaged(path.clone()));
        assert_eq!(read, expected, "{length} from {from}");
    }
    Ok(())
}

#[test]
fn a_file_longer_than_one_step_of_a_read_is_read_whole() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let path = folder.path().join("long");
    let held: Vec<u8> = (0..(8_u32 << 20) + 5).map(|place| u8::try_from(place % 241).unwrap_or(0)).collect();
    disk.write(&path, &held)?;
    assert!(lasting(&disk, &path, wide(held.len()))? == held, "the bytes of a long file");
    Ok(())
}

#[test]
fn a_late_lasting_read_says_so() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let path = folder.path().join("one");
    disk.write(&path, b"0123")?;
    let clock = SystemClock::default();
    let late = kept(&disk, &path, 0..4, Deadline::within(&clock, std::time::Duration::ZERO));
    assert_eq!(late, Err(Failure::Late(path)));
    Ok(())
}

const ROUNDS: u8 = 20;

fn replaced(disk: &Disk, path: &Path, round: u8) -> Result<Vec<u8>, Failure> {
    let draft = path.with_extension("draft");
    disk.write(&draft, &[round; 64])?;
    disk.rename(&draft, path)?;
    let read = lasting(disk, path, 1)?;
    if round % 3 == 2 {
        disk.remove(path)?;
    }
    Ok(read)
}

#[test]
fn files_replaced_and_removed_while_many_read_them_are_never_misread() -> Tested {
    let folder = tempfile::tempdir()?;
    let disk = disk();
    let (done, torn) = (AtomicBool::new(false), AtomicU64::new(0));
    let paths: Vec<_> = (0..4).map(|number| folder.path().join(format!("seg/{number}"))).collect();
    let mixed = |path: &PathBuf| {
        let read = lasting(&disk, path, 64).unwrap_or_default();
        read.iter().any(|byte| Some(byte) != read.first())
    };
    let read = || {
        while !done.load(Ordering::SeqCst) {
            torn.fetch_add(wide(paths.iter().filter(|path| mixed(path)).count()), Ordering::SeqCst);
        }
    };
    let rounds = (0..ROUNDS).flat_map(|round| paths.iter().map(move |path| (path, round)));
    let found = std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(read);
        }
        let found: Result<Vec<_>, Failure> = rounds.map(|(path, round)| replaced(&disk, path, round)).collect();
        done.store(true, Ordering::SeqCst);
        found
    })?;
    let written: Vec<Vec<u8>> = (0..ROUNDS).flat_map(|round| paths.iter().map(move |_| vec![round])).collect();
    assert_eq!((torn.load(Ordering::SeqCst), found), (0, written));
    Ok(())
}

#[cfg(windows)]
mod held {
    use std::collections::BTreeSet;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use sift_core::held::locked;
    use sift_core::time::{Clock, Moment};
    use sift_store::disk::Disk;
    use sift_store::failure::Failure;
    use sift_store::files::Files;
    use sift_store::publish::sweep;
    use sift_testkit::clock::Still;

    use super::Tested;

    #[derive(Default)]
    struct LettingGo {
        still: Still,
        held: Mutex<Option<File>>,
    }

    impl Clock for LettingGo {
        fn now(&self) -> Moment {
            self.still.now()
        }

        fn rest(&self, span: Duration) {
            drop(locked(&self.held).take());
            self.still.rest(span);
        }
    }

    fn unshared(path: &Path) -> std::io::Result<File> {
        OpenOptions::new().read(true).share_mode(0).open(path)
    }

    #[test]
    fn a_folder_with_a_file_that_another_program_holds_for_a_moment_is_moved_on_the_next_try() -> Tested {
        let folder = tempfile::tempdir()?;
        let clock = Arc::new(LettingGo::default());
        let disk = Disk::from(Arc::<LettingGo>::clone(&clock));
        let (stage, place) = (folder.path().join("stage"), folder.path().join("place"));
        disk.write(&stage.join("model.onnx"), b"packed")?;
        *locked(&clock.held) = Some(unshared(&stage.join("model.onnx"))?);
        disk.rename(&stage, &place)?;
        assert_eq!((stage.exists(), disk.length(&place.join("model.onnx"))?), (false, 6));
        *locked(&clock.held) = Some(unshared(&place.join("model.onnx"))?);
        disk.erase(&place)?;
        assert!(!place.exists());
        Ok(())
    }

    #[test]
    fn a_file_that_another_program_does_not_let_go_is_neither_moved_nor_removed_and_the_failure_says_so() -> Tested {
        let folder = tempfile::tempdir()?;
        let clock = Arc::new(Still::default());
        let disk = Disk::from(Arc::<Still>::clone(&clock));
        let (path, to) = (folder.path().join("one"), folder.path().join("two"));
        disk.write(&path, b"held")?;
        let _held = unshared(&path)?;
        let barred = Err(Failure::Barred { path: path.clone(), tries: 12 });
        assert_eq!(disk.rename(&path, &to), barred);
        assert_eq!(disk.remove(&path), barred);
        assert_eq!((path.exists(), to.exists()), (true, false));
        Ok(())
    }

    #[test]
    fn a_sweep_leaves_a_file_that_another_program_holds_to_the_next_one_and_never_waits_for_it() -> Tested {
        let folder = tempfile::tempdir()?;
        let clock = Arc::new(Still::default());
        let disk = Disk::from(Arc::<Still>::clone(&clock));
        let segments = folder.path().join("seg");
        for name in ["1.lex", "2.lex", "3.lex"] {
            disk.write(&segments.join(name), b"swept")?;
        }
        let swept = || sweep(&disk, folder.path(), &BTreeSet::new(), &["", "seg", "catalog"]);
        let held = unshared(&segments.join("2.lex"))?;
        swept()?;
        assert_eq!((disk.list(&segments)?, clock.now()), (vec!["2.lex".to_owned()], Moment::default()));
        drop(held);
        swept()?;
        assert_eq!(disk.list(&segments)?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn while_an_older_manifest_is_held_a_sweep_leaves_the_files_it_may_name() -> Tested {
        let folder = tempfile::tempdir()?;
        let disk = Disk::from(Arc::new(Still::default()));
        let (older, segment) = (folder.path().join("MANIFEST-1"), folder.path().join("seg/1.lex"));
        disk.write(&older, b"older")?;
        disk.write(&segment, b"named by the older")?;
        let named = BTreeSet::from(["MANIFEST-2".to_owned()]);
        let swept = || sweep(&disk, folder.path(), &named, &["", "seg"]);
        let held = unshared(&older)?;
        swept()?;
        assert_eq!((older.exists(), segment.exists()), (true, true));
        drop(held);
        swept()?;
        assert_eq!((older.exists(), segment.exists()), (false, false));
        Ok(())
    }
}
