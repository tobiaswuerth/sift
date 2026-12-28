use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, OpenFiles, Space};
use sift_store::manifest::{Manifest, Segment, lex_name, name, text_name};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

use crate::opening::listed;
use crate::rig::{FOLDER, Rig, Tested, raw, segment};

struct Guarded {
    memory: Memory,
    held: Mutex<Option<PathBuf>>,
}

impl Guarded {
    fn delete(&self, path: &Path, tries: u32) -> Result<(), Failure> {
        if locked(&self.held).as_deref() == Some(path) {
            return Err(Failure::Barred { path: path.to_owned(), tries });
        }
        self.memory.remove(path)
    }
}

impl OpenFiles for Guarded {
    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.memory.read(path, from, length, deadline)
    }

    fn remove_now(&self, path: &Path) -> Result<(), Failure> {
        self.delete(path, 1)
    }

    fn changed(&self, path: &Path) -> Result<u64, Failure> {
        self.memory.changed(path)
    }
}

struct Occupied {
    guarded: Guarded,
}

impl Space for Occupied {
    fn kept(&self) -> Option<&dyn OpenFiles> {
        Some(&self.guarded)
    }
}

impl Files for Occupied {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.guarded.memory.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.guarded.memory.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.guarded.memory.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.guarded.memory.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.guarded.memory.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.guarded.delete(path, 12)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.guarded.memory.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.guarded.memory.settle(folder)
    }
}

fn vacant() -> Arc<Occupied> {
    let timing: Arc<dyn Clock> = Arc::new(Still::default());
    Arc::new(Occupied { guarded: Guarded { memory: Memory::from(timing), held: Mutex::new(None) } })
}

fn hold(files: &Occupied, name: Option<&str>) {
    *locked(&files.guarded.held) = name.map(|name| Path::new(FOLDER).join(name));
}

fn segments(files: &Occupied) -> Result<Vec<String>, Failure> {
    files.list(&Path::new(FOLDER).join("seg"))
}

fn opened(files: &Arc<Occupied>) -> Result<Collection, Failure> {
    let storage: Arc<dyn Files> = Arc::<Occupied>::clone(files);
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    Collection::open(storage, clock, Path::new(FOLDER), Arc::new(Alone))
}

fn bare(name: &str) -> String {
    name.trim_start_matches("seg/").to_owned()
}

#[test]
fn a_publish_succeeds_while_another_program_holds_a_file_it_replaces() -> Tested {
    let files = vacant();
    let collection = opened(&files)?;
    let first = segment(&collection, &["# One\nalpha"])?;
    drop(collection.turn().publish(Manifest { segments: vec![first.clone()], ..Manifest::default() })?);
    let second = segment(&collection, &["# Two\nbeta"])?;
    let kept = [bare(&lex_name(second.id)), bare(&text_name(second.id))];
    hold(&files, Some(&lex_name(first.id)));
    let after = collection.turn().publish(Manifest { segments: vec![second], ..Manifest::default() })?;
    collection.files().sweep()?;
    assert_eq!(after.manifest(), collection.snapshot().manifest());
    assert_eq!(segments(&files)?, [&[bare(&lex_name(first.id))], kept.as_slice()].concat());
    hold(&files, None);
    collection.files().sweep()?;
    assert_eq!(segments(&files)?, kept);
    Ok(())
}

#[test]
fn a_publish_leaves_the_files_it_replaces_to_the_sweep_which_cannot_fail_what_is_published() -> Tested {
    let files = vacant();
    let collection = opened(&files)?;
    let first = segment(&collection, &["# One\nalpha"])?;
    drop(collection.turn().publish(Manifest { segments: vec![first.clone()], ..Manifest::default() })?);
    let second = segment(&collection, &["# Two\nbeta"])?;
    let named = |segment: &Segment| [bare(&lex_name(segment.id)), bare(&text_name(segment.id))];
    let both = [named(&first), named(&second)].concat();
    let after = collection.turn().publish(Manifest { segments: vec![second.clone()], ..Manifest::default() })?;
    assert_eq!((after.manifest(), segments(&files)?), (collection.snapshot().manifest(), both));
    collection.files().sweep()?;
    assert_eq!(segments(&files)?, named(&second));
    Ok(())
}

#[test]
fn a_file_discarded_while_another_program_holds_it_is_removed_by_the_next_sweep() -> Tested {
    let files = vacant();
    let collection = opened(&files)?;
    let names = [lex_name(40), lex_name(41)];
    for name in &names {
        collection.files().place(name, &raw(b"dropped"))?;
    }
    hold(&files, names.first().map(String::as_str));
    collection.files().discard(&names)?;
    assert_eq!(segments(&files)?, [bare(&lex_name(40))]);
    hold(&files, None);
    collection.files().sweep()?;
    assert_eq!(segments(&files)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_manifest_another_program_holds_is_removed_by_the_sweep_after_it_is_let_go() -> Tested {
    let files = vacant();
    let collection = opened(&files)?;
    let publish = || collection.turn().publish(Manifest::default()).map(|after| after.manifest().number);
    let first = publish()?;
    hold(&files, Some(&name(first)));
    let second = publish()?;
    assert!(files.list(Path::new(FOLDER))?.contains(&name(first)));
    hold(&files, None);
    collection.files().sweep()?;
    let left = files.list(Path::new(FOLDER))?;
    assert_eq!((left.contains(&name(first)), left.contains(&name(second))), (false, true));
    Ok(())
}

#[test]
fn a_publish_succeeds_while_another_program_holds_its_draft() -> Tested {
    let files = vacant();
    let collection = opened(&files)?;
    let draft = format!("tmp/{}", name(1));
    hold(&files, Some(&draft));
    let after = collection.turn().publish(Manifest::default())?;
    assert_eq!((after.manifest().number, collection.snapshot().manifest().number), (1, 1));
    assert_eq!(files.list(&Path::new(FOLDER).join("tmp"))?, [name(1)]);
    hold(&files, None);
    drop(opened(&files)?);
    assert_eq!(files.list(&Path::new(FOLDER).join("tmp"))?, Vec::<String>::new());
    Ok(())
}

#[test]
fn files_placed_and_not_published_are_discarded_only_when_named() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (name, other) = (lex_name(40), lex_name(41));
    collection.files().place(&name, &raw(b"one"))?;
    collection.files().place(&other, &raw(b"two"))?;
    collection.files().discard(&[name.clone(), lex_name(99)])?;
    let left = listed(&rig, "seg")?;
    assert_eq!(left, [other.trim_start_matches("seg/")]);
    collection.files().discard(&[name])?;
    assert_eq!(listed(&rig, "seg")?, left);
    assert_eq!(collection.turn().snapshot().manifest(), collection.snapshot().manifest());
    collection.files().sweep()?;
    assert_eq!(listed(&rig, "seg")?, left);
    Ok(())
}
