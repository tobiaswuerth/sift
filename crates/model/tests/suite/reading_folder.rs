use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::package::Trust;
use sift_model::reading_folder::{ReadingFolder, joined_names};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::reading_models::{describer_stub, lay_stubs, layout_stub, lines_stub, reader_stub};

type Tested = Result<(), Box<dyn std::error::Error>>;

pub(crate) struct Lying {
    pub(crate) inner: Memory,
    pub(crate) odd: Option<PathBuf>,
}

impl Space for Lying {}

impl Files for Lying {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        if self.odd.as_deref().is_some_and(|odd| path.starts_with(odd)) {
            return Err(Failure::Refused { path: path.to_owned(), reason: "it is no folder".to_owned() });
        }
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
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

impl Lying {
    pub(crate) fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        Self { inner: Memory::from(clock), odd: None }
    }

    fn opened(&self, folder: &Path, trust: Trust<'_>) -> Result<ReadingFolder, Unfit> {
        ReadingFolder::open(self, folder, trust, Deadline::within(&Still::default(), Duration::from_secs(60)))
    }
}

fn exchange(files: &Lying, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
    files.remove(path)?;
    files.write(path, bytes)
}

fn refusal(files: &Lying, folder: &Path) -> String {
    files.opened(folder, Trust::Contents).err().map_or_else(String::new, |unfit| unfit.to_string())
}

fn unwhole(folder: &Path, what: &str) -> String {
    format!(
        "`{}` holds no whole reading model, as it {what}: name one folder in which its packages lie side by side, one \
         of the kind reading and one of the kind layout, each as `sift-model pack` wrote it",
        folder.display()
    )
}

fn named(package: &Path) -> String {
    package.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

#[test]
fn the_packages_of_a_reading_model_are_found_by_their_kind_among_whatever_lies_beside_them() -> Tested {
    let (mut files, folder) = (Lying::new(), Path::new("reading"));
    let (reader, layout) = (reader_stub(&files, folder, "one")?, layout_stub(&files, folder, "one")?);
    files.write(&folder.join("readme.txt"), b"how these were made")?;
    files.write(&folder.join("published/config.json"), b"{}")?;
    files.write(&folder.join("package.json"), b"{\"kind\":\"embedding\"}")?;
    files.write(&folder.join("tools/package.json"), b"no recipe")?;
    files.write(&folder.join("a".repeat(64)).join("package.json"), b"{\"kind\":\"hearing\"}")?;
    for odd in [None, Some(folder.join("readme.txt"))] {
        files.odd = odd;
        for trust in [Trust::Contents, Trust::Name] {
            let model = files.opened(folder, trust)?;
            assert_eq!((model.reader(), model.layout()), (reader.as_path(), layout.as_path()));
            assert_eq!(model.name().to_string(), named(&reader));
        }
    }
    files.odd = Some(layout);
    assert!(refusal(&files, folder).ends_with("it is no folder"), "{}", refusal(&files, folder));
    Ok(())
}

#[test]
fn a_folder_without_every_part_or_with_two_of_a_kind_is_refused_with_what_is_amiss() -> Tested {
    let files = Lying::new();
    let empty = Path::new("empty");
    let nothing = "is gone or holds nothing (a drive that is not connected can leave it so)";
    assert_eq!(refusal(&files, empty), unwhole(empty, nothing));
    let strange = Path::new("strange");
    files.write(&strange.join("a-note.txt"), b"of a person")?;
    assert_eq!(refusal(&files, strange), unwhole(strange, "lacks a reading package and lacks a layout package"));
    let blind = Path::new("blind");
    let reader = reader_stub(&files, blind, "one")?;
    assert_eq!(refusal(&files, blind), unwhole(blind, "lacks a layout package"));
    assert_eq!(refusal(&files, &reader), unwhole(&reader, "is one package itself"));
    let mute = Path::new("mute");
    let layouts = [layout_stub(&files, mute, "one")?, layout_stub(&files, mute, "two")?];
    let mut names = layouts.map(|layout| named(&layout));
    names.sort_unstable();
    let [first, second] = names;
    let two = format!("holds two layout packages, `{first}` and `{second}`");
    assert_eq!(refusal(&files, mute), unwhole(mute, &format!("lacks a reading package and {two}")));
    reader_stub(&files, mute, "one")?;
    assert_eq!(refusal(&files, mute), unwhole(mute, &two));
    let double = Path::new("double");
    lay_stubs(&files, double, "one")?;
    reader_stub(&files, double, "two")?;
    assert!(refusal(&files, double).contains("as it holds two reading packages, `"), "{}", refusal(&files, double));
    Ok(())
}

#[test]
fn a_line_model_beside_the_two_parts_is_found_and_none_is_asked_for() -> Tested {
    let (files, folder) = (Lying::new(), Path::new("reading"));
    lay_stubs(&files, folder, "one")?;
    let slower = files.opened(folder, Trust::Contents)?;
    assert_eq!(slower.lines(), None);
    let lines = lines_stub(&files, folder, "one")?;
    let model = files.opened(folder, Trust::Contents)?;
    assert_eq!(model.lines(), Some(lines.as_path()));
    assert_eq!((model.name(), model.reader(), model.layout()), (slower.name(), slower.reader(), slower.layout()));
    assert_ne!(model.weights(), slower.weights());
    exchange(&files, &lines.join("letters.json"), b"[]")?;
    let torn = format!("the package file `{}/letters.json` cannot be used, as it holds 0 letters", named(&lines));
    assert!(refusal(&files, folder).starts_with(&torn), "{}", refusal(&files, folder));
    lines_stub(&files, folder, "two")?;
    assert!(refusal(&files, folder).contains("as it holds two lines packages, `"), "{}", refusal(&files, folder));
    Ok(())
}

#[test]
fn a_describing_model_beside_the_two_parts_is_found_with_or_without_a_line_model_and_none_is_asked_for() -> Tested {
    let (files, folder) = (Lying::new(), Path::new("reading"));
    lay_stubs(&files, folder, "one")?;
    let mute = files.opened(folder, Trust::Contents)?;
    assert_eq!((mute.lines(), mute.describer()), (None, None));
    let describer = describer_stub(&files, folder, "one")?;
    let model = files.opened(folder, Trust::Contents)?;
    assert_eq!((model.lines(), model.describer()), (None, Some(describer.as_path())));
    assert_eq!((model.name(), model.reader(), model.layout()), (mute.name(), mute.reader(), mute.layout()));
    let lines = lines_stub(&files, folder, "one")?;
    let whole = files.opened(folder, Trust::Name)?;
    assert_eq!((whole.lines(), whole.describer()), (Some(lines.as_path()), Some(describer.as_path())));
    exchange(&files, &describer.join("cpu/fold.onnx"), b"other")?;
    let changed = format!("the package folder is named {} but its contents hash to ", named(&describer));
    assert!(refusal(&files, folder).starts_with(&changed), "{}", refusal(&files, folder));
    describer_stub(&files, folder, "two")?;
    assert!(refusal(&files, folder).contains("as it holds two describing packages, `"), "{}", refusal(&files, folder));
    Ok(())
}

#[test]
fn a_part_that_cannot_be_used_is_named_with_its_package() -> Tested {
    let (files, folder) = (Lying::new(), Path::new("reading"));
    lay_stubs(&files, folder, "one")?;
    let model = files.opened(folder, Trust::Contents)?;
    let (reader, layout) = (named(model.reader()), named(model.layout()));
    exchange(&files, &model.reader().join("cpu/fold.onnx"), b"")?;
    let empty = format!("the package file `{reader}/cpu/fold.onnx` cannot be used, as it is empty: ");
    assert!(refusal(&files, folder).starts_with(&empty), "{}", refusal(&files, folder));
    exchange(&files, &model.reader().join("cpu/fold.onnx"), b"other")?;
    let changed = format!("the package folder is named {reader} but its contents hash to ");
    assert!(refusal(&files, folder).starts_with(&changed), "{}", refusal(&files, folder));
    exchange(&files, &model.reader().join("cpu/fold.onnx"), b"one")?;
    exchange(&files, &model.layout().join("cpu/layout.onnx"), b"other")?;
    assert_eq!(files.opened(folder, Trust::Name)?, model);
    let altered = format!("the package folder is named {layout} but its contents hash to ");
    assert!(refusal(&files, folder).starts_with(&altered), "{}", refusal(&files, folder));
    exchange(&files, &model.layout().join("package.json"), b"{")?;
    let torn = format!("the package file `{layout}/package.json` cannot be used, as it ");
    assert!(refusal(&files, folder).starts_with(&torn), "{}", refusal(&files, folder));
    Ok(())
}

#[test]
fn the_weights_of_a_folder_name_every_package_of_it_in_the_order_a_worker_tells_them() -> Tested {
    let (files, folder) = (Lying::new(), Path::new("reading"));
    lay_stubs(&files, folder, "one")?;
    lines_stub(&files, folder, "one")?;
    describer_stub(&files, folder, "one")?;
    let model = files.opened(folder, Trust::Contents)?;
    let parts = model.parts();
    let names = parts.iter().map(|part| ContentHash::parsed(&named(part.folder))).collect::<Option<Vec<_>>>();
    let mut told = names.ok_or("names that are hashes")?;
    assert_eq!((told.len(), told.first()), (4, Some(&model.name())));
    assert_eq!(model.weights(), joined_names(&told));
    told.reverse();
    assert_ne!(model.weights(), joined_names(&told));
    Ok(())
}
