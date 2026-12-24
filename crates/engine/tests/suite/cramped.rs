use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_engine::call::Wait;
use sift_engine::engine::{Engine, Options};
use sift_engine::home::Home;
use sift_model::libraries::ModelRoute;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::{Still, Ticking};

use crate::rig::{Rig, Tested, Unplugged, options, settled, sync, worker_program};
use crate::routes::set;

struct Cramped {
    inner: Disk,
    free: Arc<AtomicU64>,
    growing: Option<PathBuf>,
    times: AtomicUsize,
}

impl Space for Cramped {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(self.free.load(Ordering::SeqCst))
    }
}

impl Files for Cramped {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let read = self.inner.read(path, from, length, deadline);
        let left = self.times.load(Ordering::SeqCst);
        if self.growing.as_deref() == Some(path) && left > 0 {
            self.times.store(left.saturating_sub(1), Ordering::SeqCst);
            let written = fs::read(path).and_then(|bytes| fs::write(path, [bytes, b"+".to_vec()].concat()));
            assert!(written.is_ok(), "{written:?}");
        }
        read
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

#[test]
fn a_sync_whose_merge_waits_for_space_says_so_with_both_numbers_until_there_is_room() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("n0.md", "amber cedar 0")])?;
    rig.add("notes", &folder)?;
    let (free, clock) = (Arc::new(AtomicU64::new(0)), Arc::<Still>::clone(&rig.clock));
    let files =
        Cramped { inner: Disk::from(clock), free: Arc::clone(&free), growing: None, times: AtomicUsize::new(0) };
    let home = Home::new(&rig.home.folder, Arc::new(files), Arc::<Still>::clone(&rig.clock));
    let engine = Engine::open(home, options(), Arc::new(Unplugged))?;
    let mut notes = Vec::new();
    for number in 0..10 {
        fs::write(folder.join(format!("n{number}.md")), format!("amber cedar {number}"))?;
        free.store(if number < 9 { 0 } else { 1 << 40 }, Ordering::SeqCst);
        notes.extend(sync(&engine, &["notes"], Wait::Words)?.into_iter().map(|told| (told.fault, told.note)));
        settled(&engine);
    }
    let quiet = (None, None);
    assert_eq!(notes.iter().take(7).filter(|told| **told != quiet).count(), 0, "{notes:?}");
    let told = notes.get(7).and_then(|(_, note)| note.clone()).ok_or("the eighth sync says what waits")?;
    assert!(
        told.starts_with("a merge waits for space: it needs ") && told.ends_with(" bytes and 0 are free"),
        "{told}"
    );
    assert_eq!(notes.last(), Some(&quiet));
    Ok(())
}

#[test]
fn a_file_of_the_home_that_another_program_never_stops_writing_is_given_up_with_the_reason() -> Tested {
    let rig = Rig::new()?;
    rig.home.put("note.txt", b"one")?;
    let path = rig.home.folder.join("note.txt");
    let growing = |times: usize| {
        let clock = Arc::new(Ticking::default());
        clock.tick(Duration::from_millis(50));
        let inner = Disk::from(Arc::<Still>::clone(&rig.clock));
        let files =
            Cramped { inner, free: Arc::default(), growing: Some(path.clone()), times: AtomicUsize::new(times) };
        Home::new(&rig.home.folder, Arc::new(files), clock).get("note.txt")
    };
    assert_eq!(growing(2)?, Some(b"one++".to_vec()));
    let told = growing(usize::MAX).err().ok_or("a fault")?.to_string();
    assert!(told.starts_with(&path.display().to_string()) && told.contains("changes without a pause"), "{told}");
    Ok(())
}

#[test]
fn a_merge_that_waits_is_told_beside_what_the_model_has_to_say() -> Tested {
    let rig = set(ModelRoute::Rtx)?;
    let folder = rig.dir.path().join("data").join("notes");
    let files = Cramped {
        inner: Disk::from(Arc::<Still>::clone(&rig.clock)),
        free: Arc::default(),
        growing: None,
        times: AtomicUsize::new(0),
    };
    let home = Home::new(&rig.home.folder, Arc::new(files), Arc::<Still>::clone(&rig.clock));
    let engine = Engine::open(home, Options { program: worker_program()?, ..options() }, Arc::new(Unplugged))?;
    let mut last = None;
    for number in 0..8 {
        fs::write(folder.join(format!("n{number}.md")), format!("amber cedar {number}"))?;
        last = sync(&engine, &["notes"], Wait::Meaning)?.into_iter().next();
        settled(&engine);
    }
    let note = last.and_then(|told| told.note).ok_or("a note")?;
    assert!(note.starts_with("set to rtx, runs on cpu: ") && note.contains("; a merge waits for space: "), "{note}");
    Ok(())
}
