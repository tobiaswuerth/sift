use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::num::wide;
use sift_store::handles::{Handles, MOST_IDLE};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Opener {
    opened: Cell<u32>,
    alive: Arc<()>,
}

impl Opener {
    fn new() -> Self {
        Self { opened: Cell::new(0), alive: Arc::new(()) }
    }

    fn open(&self) -> Arc<()> {
        self.opened.set(self.opened.get().saturating_add(1));
        Arc::clone(&self.alive)
    }

    fn open_now(&self) -> usize {
        Arc::strong_count(&self.alive).saturating_sub(1)
    }

    fn read(&self, handles: &Handles<Arc<()>>, path: &str) -> io::Result<()> {
        handles.lent(Path::new(path), || Ok(self.open()), |_| Ok(()))
    }
}

#[test]
fn at_most_512_handles_wait_for_their_next_reader() {
    assert_eq!(MOST_IDLE, 512);
}

#[test]
fn a_file_read_a_thousand_times_is_opened_once() -> Tested {
    let (handles, opener) = (Handles::new(MOST_IDLE), Opener::new());
    for _ in 0..1_000 {
        opener.read(&handles, "seg/one.lex")?;
    }
    assert_eq!((opener.opened.get(), opener.open_now()), (1, 1));
    Ok(())
}

#[test]
fn two_readers_of_one_file_at_once_have_a_handle_each_and_both_are_used_again() -> Tested {
    let (handles, opener) = (Handles::new(MOST_IDLE), Opener::new());
    let path = Path::new("seg/one.vec");
    for _ in 0..3 {
        handles.lent(path, || Ok(opener.open()), |_| handles.lent(path, || Ok(opener.open()), |_| Ok(())))?;
    }
    assert_eq!((opener.opened.get(), opener.open_now()), (2, 2));
    Ok(())
}

#[test]
fn the_handle_that_waited_longest_is_closed_where_more_wait_than_there_is_room_for() -> Tested {
    let (handles, opener) = (Handles::new(2), Opener::new());
    for path in ["one", "two", "one", "three"] {
        opener.read(&handles, path)?;
    }
    assert_eq!((opener.opened.get(), opener.open_now()), (3, 2));
    opener.read(&handles, "one")?;
    assert_eq!(opener.opened.get(), 3);
    opener.read(&handles, "two")?;
    assert_eq!((opener.opened.get(), opener.open_now()), (4, 2));
    Ok(())
}

#[test]
fn a_file_whose_handles_are_all_given_up_keeps_no_other_from_being_closed() -> Tested {
    let (handles, opener) = (Handles::new(2), Opener::new());
    opener.read(&handles, "one")?;
    handles.lent(
        Path::new("one"),
        || Ok(opener.open()),
        |_| {
            handles.closed(&[Path::new("other")], || ());
            Ok(())
        },
    )?;
    for path in ["two", "three", "four", "five"] {
        opener.read(&handles, path)?;
    }
    assert_eq!((opener.opened.get(), opener.open_now()), (5, 2));
    Ok(())
}

#[test]
fn however_many_files_are_read_no_more_handles_wait_than_there_is_room_for() -> Tested {
    for most in [0, 1, 64, 65, MOST_IDLE] {
        let (handles, opener) = (Handles::new(most), Opener::new());
        for number in 0..2_000 {
            opener.read(&handles, &format!("seg/{number}"))?;
            assert!(opener.open_now() <= most, "{} of {most}", opener.open_now());
        }
        assert!(opener.open_now() >= most.div_ceil(2), "{} of {most}", opener.open_now());
    }
    Ok(())
}

#[test]
fn a_handle_that_failed_to_open_or_to_read_is_not_kept() {
    let (handles, opener) = (Handles::new(MOST_IDLE), Opener::new());
    let path = Path::new("seg/one.lex");
    let refusal = || io::Error::from(io::ErrorKind::NotFound);
    let unopened = handles.lent(path, || Err(refusal()), |_: &mut Arc<()>| Ok(()));
    assert_eq!(unopened.map_err(|error| error.kind()), Err(io::ErrorKind::NotFound));
    let unread = handles.lent(path, || Ok(opener.open()), |_| Err::<(), _>(refusal()));
    assert_eq!(unread.map_err(|error| error.kind()), Err(io::ErrorKind::NotFound));
    assert_eq!((opener.opened.get(), opener.open_now()), (1, 0));
}

#[test]
fn when_a_kept_handle_fails_the_file_is_opened_anew_and_its_other_kept_handles_are_closed() -> Tested {
    let handles = Handles::new(MOST_IDLE);
    let (path, age, tried) = (Path::new("seg/one.lex"), Cell::new(1), Cell::new(0));
    let open = || Ok(age.get());
    let read = |handle: &mut u32| {
        tried.set(tried.get() + 1);
        if *handle == age.get() { Ok(*handle) } else { Err(io::Error::from(io::ErrorKind::NotConnected)) }
    };
    handles.lent(path, open, |_| handles.lent(path, open, read))?;
    age.set(2);
    tried.set(0);
    assert_eq!((handles.lent(path, open, read)?, tried.get()), (2, 2));
    handles.lent(path, open, |_| handles.lent(path, open, read))?;
    assert_eq!(tried.get(), 3);
    let gone = handles.lent(path, open, |_| Err::<u32, _>(io::Error::from(io::ErrorKind::NotConnected)));
    assert_eq!(gone.map_err(|error| error.kind()), Err(io::ErrorKind::NotConnected));
    Ok(())
}

#[test]
fn the_handles_of_a_path_and_of_what_lies_below_it_are_closed_before_it_is_changed() -> Tested {
    let (handles, opener) = (Handles::new(MOST_IDLE), Opener::new());
    let paths = ["stage/one", "stage/deep/two", "stage-two/three", "four"];
    for path in paths {
        opener.read(&handles, path)?;
    }
    let during = handles.closed(&[Path::new("stage"), Path::new("four")], || opener.open_now());
    assert_eq!((during, opener.open_now(), opener.opened.get()), (1, 1, 4));
    opener.read(&handles, "stage-two/three")?;
    assert_eq!(opener.opened.get(), 4);
    Ok(())
}

#[test]
fn a_handle_in_use_or_opened_while_its_path_is_changed_is_not_kept() -> Tested {
    let (handles, opener) = (Handles::new(MOST_IDLE), Opener::new());
    let path = Path::new("one");
    handles.lent(
        path,
        || Ok(opener.open()),
        |_| {
            handles.closed(&[path], || ());
            Ok(())
        },
    )?;
    assert_eq!((opener.opened.get(), opener.open_now()), (1, 0));
    handles.closed(&[path], || opener.read(&handles, "one"))?;
    assert_eq!((opener.opened.get(), opener.open_now()), (2, 0));
    Ok(())
}

const WAIT: Duration = Duration::from_secs(5);

struct Ringing<'a> {
    written: u64,
    ring: Option<&'a (dyn Fn() + Sync)>,
}

impl Drop for Ringing<'_> {
    fn drop(&mut self) {
        self.ring.iter().for_each(|ring| ring());
    }
}

#[test]
fn a_handle_taken_while_the_handles_of_its_path_are_being_closed_is_not_kept() -> Tested {
    let (closing, taken, over) = (Latch::default(), Latch::default(), Latch::default());
    let ring = || {
        closing.release();
        taken.closed_after(WAIT);
    };
    let handles = Handles::new(MOST_IDLE);
    let (one, two) = (Path::new("one"), Path::new("two"));
    let written = AtomicU64::new(1);
    let open = || Ok(Ringing { written: written.load(Ordering::SeqCst), ring: None });
    std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            closing.closed_after(WAIT);
            handles.lent(two, open, |_| {
                taken.release();
                over.closed_after(WAIT);
                Ok(())
            })
        });
        let changed = handles.closed(&[one, two], || {
            handles.lent(one, || Ok(Ringing { written: 1, ring: Some(&ring) }), |_| Ok(()))?;
            handles.lent(two, open, |_| Ok(()))?;
            written.store(2, Ordering::SeqCst);
            Ok::<(), io::Error>(())
        });
        over.release();
        changed.and_then(|()| reader.join().unwrap_or_else(|_| Err(io::ErrorKind::Other.into())))
    })?;
    assert_eq!(handles.lent(two, open, |handle| Ok(handle.written))?, 2);
    Ok(())
}

const CHANGES: u64 = 400;

#[test]
fn no_reader_is_lent_a_handle_from_before_a_change_that_is_done() {
    let handles: Handles<u64> = Handles::new(4);
    let paths: Vec<PathBuf> = (0..6).map(|number| PathBuf::from(format!("seg/{number}"))).collect();
    let written: Vec<AtomicU64> = paths.iter().map(|_| AtomicU64::new(0)).collect();
    let settled: Vec<AtomicU64> = paths.iter().map(|_| AtomicU64::new(0)).collect();
    let stale = AtomicU64::new(0);
    let files = || paths.iter().zip(written.iter().zip(&settled));
    let old = |(path, (now, done)): (&PathBuf, (&AtomicU64, &AtomicU64))| {
        let least = done.load(Ordering::SeqCst);
        let seen = handles.lent(path, || Ok(now.load(Ordering::SeqCst)), |handle| Ok(*handle));
        seen.is_ok_and(|seen| seen < least)
    };
    let read = || {
        while settled.iter().any(|done| done.load(Ordering::SeqCst) < CHANGES) {
            stale.fetch_add(wide(files().filter(|file| old(*file)).count()), Ordering::SeqCst);
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(read);
        }
        for (path, (now, done)) in files() {
            for change in 1..=CHANGES {
                handles.closed(&[path], || now.store(change, Ordering::SeqCst));
                done.store(change, Ordering::SeqCst);
            }
        }
    });
    assert_eq!(stale.load(Ordering::SeqCst), 0);
}
