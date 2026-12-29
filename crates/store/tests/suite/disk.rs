use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::catalog::{Entry, State};
use sift_store::clock::SystemClock;
use sift_store::disk::{Disk, checked, checked_read, whole};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io, Space, clear, replace};
use sift_store::layer::LayerWriter;
use sift_store::layer_writing::LayerWriting;
use sift_store::lock::Lock;
use sift_store::manifest::catalog_name;
use sift_store::publish::{drafted, promote};
use sift_store::spool::Spool;
use sift_testkit::catalogs::encoded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn disk() -> (Disk, Arc<SystemClock>) {
    let clock = Arc::new(SystemClock::default());
    (Disk::from(Arc::<SystemClock>::clone(&clock)), clock)
}

const MEBIBYTE: u64 = 1 << 20;

#[test]
fn a_volume_reports_room() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, _) = disk();
    assert!(disk.free(folder.path())? > MEBIBYTE);
    Ok(())
}

#[test]
fn the_time_of_a_files_last_change_is_told_in_nanoseconds_and_one_before_1970_as_the_first() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, _) = disk();
    let path = folder.path().join("one.bin");
    assert_eq!(disk.changed(&path), Err(Failure::Missing(path.clone())));
    disk.write(&path, b"0123456789")?;
    let day = Duration::from_hours(24);
    let before = UNIX_EPOCH.checked_sub(day).ok_or("a day before")?;
    for (at, wanted) in [(UNIX_EPOCH + Duration::from_millis(1_500), 1_500_000_000), (before, 0), (UNIX_EPOCH, 0)] {
        std::fs::File::options().write(true).open(&path)?.set_modified(at)?;
        assert_eq!(disk.changed(&path)?, wanted);
    }
    Ok(())
}

#[test]
fn a_file_is_replaced_whole_though_a_kill_left_a_draft_beside_it() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, clock) = disk();
    let soon = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let path = folder.path().join("kept.txt");
    disk.write(&folder.path().join("kept.txt.new"), b"half")?;
    for text in [b"first", b"later"] {
        replace(&disk, &path, text)?;
        assert_eq!(disk.read(&path, 0, 5, soon)?, text);
        assert_eq!(disk.list(folder.path())?, ["kept.txt"]);
    }
    clear(&disk, &path)?;
    clear(&disk, &path)?;
    assert_eq!(disk.list(folder.path())?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_file_system_that_does_not_measure_its_room_has_room_for_everything() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let unmeasured = sift_testkit::memory::Memory::from(clock);
    assert_eq!(unmeasured.free(Path::new("anywhere"))?, u64::MAX);
    Ok(())
}

#[test]
fn a_file_written_is_read_back_listed_renamed_linked_and_removed() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, clock) = disk();
    let soon = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let path = folder.path().join("deep/er/one.bin");
    disk.write(&path, b"0123456789")?;
    assert_eq!(disk.length(&path)?, 10);
    assert_eq!(disk.read(&path, 2, 5, soon)?, b"23456");
    assert_eq!(disk.read(&path, 0, 0, soon)?, b"");
    assert_eq!(disk.write(&path, b"again"), Err(Failure::Exists(path.clone())));
    let moved = folder.path().join("deep/moved/two.bin");
    disk.rename(&path, &moved)?;
    assert_eq!(disk.rename(&path, &moved), Err(Failure::Missing(path.clone())));
    let linked = folder.path().join("linked/three.bin");
    disk.link(&moved, &linked)?;
    assert_eq!(disk.link(&moved, &linked), Err(Failure::Exists(linked.clone())));
    assert_eq!(disk.link(&path, &folder.path().join("four.bin")), Err(Failure::Missing(path.clone())));
    assert_eq!(disk.read(&linked, 0, 10, soon)?, b"0123456789");
    disk.write(&folder.path().join("deep/a.bin"), b"")?;
    assert_eq!(disk.list(&folder.path().join("deep"))?, ["a.bin", "er", "moved"]);
    assert_eq!(disk.list(&folder.path().join("absent"))?.len(), 0);
    disk.settle(&folder.path().join("deep"))?;
    assert_eq!(disk.settle(&folder.path().join("absent")), Err(Failure::Missing(folder.path().join("absent"))));
    disk.remove(&moved)?;
    assert_eq!(disk.remove(&moved), Err(Failure::Missing(moved.clone())));
    assert_eq!(disk.length(&moved), Err(Failure::Missing(moved.clone())));
    assert_eq!(disk.read(&moved, 0, 1, soon), Err(Failure::Missing(moved)));
    Ok(())
}

#[test]
fn a_file_that_another_program_wrote_settles_as_it_is_and_one_that_is_not_there_is_missing() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, _) = disk();
    let path = folder.path().join("engine.bin");
    std::fs::write(&path, b"built elsewhere")?;
    disk.settle(&path)?;
    assert_eq!(std::fs::read(&path)?, b"built elsewhere");
    let absent = folder.path().join("absent.bin");
    assert_eq!(disk.settle(&absent), Err(Failure::Missing(absent.clone())));
    assert!(!absent.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn created_files_and_folders_are_private_to_their_owner() -> Tested {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir()?;
    let (disk, _) = disk();
    let path = folder.path().join("private/one.bin");
    disk.write(&path, b"data")?;
    let mode = |at: &Path| -> std::io::Result<u32> { Ok(fs::metadata(at)?.permissions().mode() & 0o777) };
    assert_eq!(mode(&path)?, 0o600);
    assert_eq!(mode(&folder.path().join("private"))?, 0o700);
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_folder_the_file_system_refuses_settles_as_refused_every_time() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, _) = disk();
    let file = folder.path().join("one.bin");
    std::fs::write(&file, b"x")?;
    let refused = std::path::PathBuf::from(format!("{}/", file.display()));
    let first = disk.settle(&refused).err();
    assert!(matches!(first, Some(Failure::Refused { .. } | Failure::Denied(_))), "{first:?}");
    assert_eq!(disk.settle(&refused).err(), first);
    let absent = folder.path().join("absent");
    assert_eq!(disk.settle(&absent), Err(Failure::Missing(absent)));
    Ok(())
}

#[test]
fn a_read_that_is_late_short_or_refused_says_which() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, clock) = disk();
    let path = folder.path().join("one.bin");
    disk.write(&path, b"0123")?;
    let late = Deadline::within(clock.as_ref(), Duration::ZERO);
    assert_eq!(disk.read(&path, 0, 4, late), Err(Failure::Late(path.clone())));
    let soon = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    assert_eq!(disk.read(&path, 2, 4, soon), Err(Failure::Damaged(path.clone())));
    assert!(matches!(disk.list(&path), Err(Failure::Refused { .. })));
    assert!(matches!(disk.write(&path.join("below"), b""), Err(Failure::Refused { .. } | Failure::Exists(_))));
    let cache = Cache::new(0);
    let io = Io { files: &disk, cache: &cache, deadline: soon };
    assert_eq!(io.whole(&path)?, b"0123");
    assert_eq!(io.whole(Path::new("absent")), Err(Failure::Missing("absent".into())));
    Ok(())
}

#[test]
fn the_system_clock_never_runs_backwards() {
    let clock = SystemClock::default();
    let first = clock.now();
    let deadline = Deadline::within(&clock, Duration::from_secs(5));
    let mut samples = vec![first];
    while samples.last() == Some(&first) && !deadline.passed(&clock) {
        samples.push(clock.now());
    }
    let mut sorted = samples.clone();
    sorted.sort();
    assert_eq!(sorted, samples);
    assert_eq!(samples.last().map(|last| *last > first), Some(true));
}

#[test]
fn a_store_is_owned_by_one_holder_at_a_time() -> Tested {
    let folder = tempfile::tempdir()?;
    let store = folder.path().join("store");
    let held = Lock::hold(&store)?;
    assert_eq!(Lock::hold(&store).err(), Some(Failure::Owned(store.clone())));
    drop(held);
    drop(Lock::hold(&store)?);
    std::fs::write(folder.path().join("file"), b"")?;
    assert!(matches!(Lock::hold(&folder.path().join("file")), Err(Failure::Refused { .. } | Failure::Exists(_))));
    Ok(())
}

#[test]
fn every_failure_says_what_happened_and_what_to_do() {
    let path = Path::new("x").to_owned();
    assert_eq!(Failure::Missing(path.clone()).to_string(), "x is missing");
    assert_eq!(Failure::Exists(path.clone()).to_string(), "x exists already");
    assert_eq!(Failure::Owned(path.clone()).to_string(), "another sift process owns the store at x: stop it first");
    assert_eq!(Failure::Late(path.clone()).to_string(), "reading x passed its deadline");
    let damaged = Failure::Damaged(path.clone()).to_string();
    let advice = "the next sync derives what it held anew, as a store holds derived data only";
    assert_eq!(damaged, format!("x is damaged: {advice}"));
    assert_eq!(Failure::Damaged(path.clone()).unusable(), Some(path.as_path()));
    assert_eq!(Failure::Missing(path.clone()).unusable(), Some(path.as_path()));
    assert_eq!(Failure::Late(path.clone()).unusable(), None);
    assert_eq!(Failure::Refused { path, reason: "no".to_owned() }.to_string(), "x: no");
}

#[test]
fn bytes_the_drive_cannot_give_back_are_damaged_and_a_file_that_another_holds_is_not() {
    let path = Path::new("store/seg/3.text");
    let (spoiled, held) = if cfg!(windows) { (vec![23, 323, 1392], 32) } else { (vec![74, 117], 11) };
    for code in spoiled {
        let read = whole::<Vec<u8>>(Err(io::Error::from_raw_os_error(code)), path);
        assert_eq!(read, Err(Failure::Damaged(path.to_owned())), "{code}");
    }
    let short = whole::<Vec<u8>>(Err(io::Error::from(io::ErrorKind::UnexpectedEof)), path);
    assert_eq!(short, Err(Failure::Damaged(path.to_owned())));
    let barred = whole::<Vec<u8>>(Err(io::Error::from_raw_os_error(held)), path);
    assert_eq!(barred.err().and_then(|failure| failure.unusable().map(Path::to_owned)), None);
    assert_eq!(whole(Ok(vec![7]), path), Ok(vec![7]));
}

#[test]
fn a_read_that_the_drive_fails_is_damage_only_where_the_drive_still_keeps_what_is_written_beside_the_file() -> Tested {
    let folder = tempfile::tempdir()?;
    let (reached, gone) = (folder.path().join("3.text"), folder.path().join("unplugged").join("3.text"));
    let codes = if cfg!(windows) { vec![27, 30, 1117] } else { vec![5] };
    for code in codes {
        std::fs::write(folder.path().join("3.text.probe"), "left by a process that was ended")?;
        let read = |path: &Path| whole::<Vec<u8>>(Err(io::Error::from_raw_os_error(code)), path);
        assert_eq!(read(&reached), Err(Failure::Damaged(reached.clone())), "{code}");
        assert!(matches!(read(&gone), Err(Failure::Refused { .. })), "{code}");
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 0, "{code}: nothing is left behind");
    }
    Ok(())
}

#[test]
fn a_permission_denied_write_is_told_plainly_what_happened_and_what_to_do() {
    let path = Path::new("store/LOCK").to_owned();
    let error = io::Error::new(io::ErrorKind::PermissionDenied, "Access is denied. (os error 5)");
    let refused = checked::<()>(Err(error), &path);
    assert_eq!(refused, Err(Failure::Denied(path)));
    let said = refused.err().map_or_else(String::new, |failure| failure.to_string());
    assert_eq!(said, "store/LOCK cannot be written: make its folder writable or give permission, then try again");
}

#[test]
fn erasing_a_folder_removes_everything_under_it_and_a_missing_folder_is_fine() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, _) = disk();
    let target = folder.path().join("gone");
    let deep = target.join("below");
    std::fs::create_dir_all(&deep)?;
    disk.write(&deep.join("file.bin"), b"bytes")?;
    disk.write(&folder.path().join("kept.bin"), b"bytes")?;
    disk.erase(&target)?;
    assert!(!target.exists());
    assert!(folder.path().join("kept.bin").exists());
    disk.erase(&target)?;
    Ok(())
}

#[test]
fn a_stray_folder_in_a_store_is_swept_with_what_it_holds() -> Tested {
    let store = tempfile::tempdir()?;
    let (disk, _) = disk();
    disk.write(&store.path().join("seg/stray/inside.bin"), b"left behind")?;
    disk.write(&store.path().join("tmp/draft/part.bin"), b"left behind")?;
    sift_store::publish::sweep(&disk, store.path(), &std::collections::BTreeSet::new(), &["seg", "tmp"])?;
    assert_eq!(
        [disk.list(&store.path().join("seg"))?, disk.list(&store.path().join("tmp"))?],
        [Vec::<String>::new(), Vec::new()]
    );
    Ok(())
}

#[test]
fn the_system_clock_rests_for_the_span_given() {
    let clock = SystemClock::default();
    let before = clock.now();
    clock.rest(Duration::from_millis(2));
    assert!(clock.now().since(before) >= Duration::from_millis(2));
}

#[test]
fn erasing_what_is_not_a_folder_is_refused_and_leaves_it_alone() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, _) = disk();
    let path = folder.path().join("one.bin");
    disk.write(&path, b"kept")?;
    assert!(matches!(disk.erase(&path), Err(Failure::Refused { .. })));
    assert_eq!(disk.length(&path)?, 4);
    disk.erase(&folder.path().join("absent"))?;
    Ok(())
}

#[test]
fn a_layer_written_on_disk_through_spilled_runs_is_the_layer_encoded_at_once_and_leaves_no_spool() -> Tested {
    let folder = tempfile::tempdir()?;
    let (disk, clock) = disk();
    let soon = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let held = |number: u64| Entry {
        path: format!("notes/{number:05}.md"),
        state: State::Entered {
            size: number,
            changed: 3,
            content: Some(ContentHash::of(&(number % 90).to_le_bytes())),
        },
    };
    let entries: Vec<Entry> = (0..700).map(held).collect();
    let name = catalog_name(1);
    let spools = LayerWriter::SPOOLS.map(|tag| Spool::new(&disk, drafted(folder.path(), &format!("{name}.{tag}"))));
    let mut writer = LayerWriter::sorting(disk.create(&drafted(folder.path(), &name))?, spools, 100, soon)?;
    for entry in &entries {
        writer.add(entry.clone())?;
    }
    let imprint = writer.finish()?;
    promote(&disk, folder.path(), &name)?;
    let (expected, cache) = (encoded(&entries)?, Cache::new(0));
    let io = Io { files: &disk, cache: &cache, deadline: soon };
    assert_eq!(imprint, expected.imprint);
    assert!(io.whole(&folder.path().join(&name))? == expected.bytes, "the layer on disk");
    assert_eq!(disk.list(&folder.path().join("tmp"))?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_folder_that_may_not_be_listed_is_told_with_the_way_out() {
    let path = Path::new("a-store");
    let denied = checked_read::<()>(Err(io::ErrorKind::PermissionDenied.into()), path);
    let said = denied.err().map(|failure| failure.to_string());
    let denial = io::Error::from(io::ErrorKind::PermissionDenied);
    let wanted = format!("a-store: {denial}: give permission to read it, then try again");
    assert_eq!(said, Some(wanted));
}

#[test]
fn a_probe_that_a_crash_left_beside_any_file_of_a_store_goes_with_the_sweep_and_nothing_else_does() -> Tested {
    let (disk, _clock) = disk();
    let store = tempfile::tempdir()?;
    let [probes, stay] = [["DOUBTED.probe", "MANIFEST-3.probe"], ["DOUBTED", "a-note.txt"]];
    for name in probes.iter().chain(&stay) {
        std::fs::write(store.path().join(name), "probe")?;
    }
    sift_store::publish::sweep(&disk, store.path(), &std::collections::BTreeSet::new(), &[""])?;
    assert_eq!(disk.list(store.path())?, ["DOUBTED", "a-note.txt"]);
    Ok(())
}
