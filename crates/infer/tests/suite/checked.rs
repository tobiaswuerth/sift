use std::fs::{self, File};
use std::io::{self, PipeReader, PipeWriter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_infer::work::pictures::PictureMeans;
use sift_infer::work::serving::{NewsOut, WorkerMeans, serve};
use sift_model::checks::CheckRecords;
use sift_model::describing_package::DescribingPackage;
use sift_model::layout_package::LayoutPackage;
use sift_model::lines_package::LinesPackage;
use sift_model::package::{Device, Package, Trust};
use sift_model::reading_package::ReadingPackage;
use sift_model::rechecks::{RECHECK_AFTER, Rechecking};
use sift_model::unfit::Unfit;
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_store::clock::machine_calendar;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::Still;
use sift_testkit::dated::age;
use sift_testkit::tiny::TinyModel;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::layout_package::layout_bench;
use crate::line_package::lines_bench;
use crate::reading_decoder::bench;
use crate::rig::{model, model_folder};
use crate::routes::RTX_PROVIDER;
use crate::session::runtime;
use crate::talk::{HELD, Talk, graph_form, loading, program};
use crate::worker::prepared_under;

const FAR_LATER: Duration = Duration::from_hours(24 * 365 * 200);

struct Tallied {
    inner: Disk,
    read: AtomicU64,
    stuck: AtomicBool,
}

impl Space for Tallied {
    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.inner.changed(file)
    }
}

impl Files for Tallied {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let read = self.inner.read(path, from, length, deadline)?;
        self.read.fetch_add(wide(read.len()), Ordering::SeqCst);
        Ok(read)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        if self.stuck.load(Ordering::SeqCst) { Err(Failure::Denied(path.to_owned())) } else { self.inner.remove(path) }
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

impl Default for Tallied {
    fn default() -> Self {
        let still: Arc<dyn Clock> = Arc::new(Still::default());
        Self { inner: Disk::from(still), read: AtomicU64::new(0), stuck: AtomicBool::new(false) }
    }
}

fn total(files: &Tallied) -> u64 {
    files.read.load(Ordering::SeqCst)
}

struct Serving {
    files: Arc<Tallied>,
    to: PipeWriter,
    from: PipeReader,
    served: JoinHandle<io::Result<()>>,
}

impl Serving {
    fn begun(records: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let files = Arc::new(Tallied::default());
        let shared: Arc<dyn Files> = Arc::<Tallied>::clone(&files);
        let (input, to) = io::pipe()?;
        let (from, output) = io::pipe()?;
        let means = WorkerMeans {
            runtime: runtime()?.clone(),
            providers: PathBuf::from("providers"),
            files: shared,
            clock: Arc::new(Still::default()),
            checks: Some(Arc::new(CheckRecords {
                folder: records.to_owned(),
                calendar: Arc::new(|| FAR_LATER),
                told: Box::new(|_package, failure| assert_eq!(Some(failure), None)),
            })),
            out: Arc::new(NewsOut::new(Box::new(output))),
            pictures: PictureMeans::threads(),
        };
        let served = std::thread::spawn(move || serve(input, means));
        Ok(Self { files, to, from, served })
    }

    fn loaded(&mut self, kind: ModelKind, folder: &Path) -> Result<Result<u64, String>, Box<dyn std::error::Error>> {
        self.asked(&loading(HELD, kind, folder, graph_form(), 1))
    }

    fn asked(&mut self, load: &WorkerOrder) -> Result<Result<u64, String>, Box<dyn std::error::Error>> {
        let before = total(&self.files);
        send(&mut self.to, load)?;
        let mut news = None;
        while news.as_ref().is_none_or(|news| matches!(news, WorkerNews::Sign(_))) {
            news = Some(receive::<WorkerNews>(&mut self.from)?.ok_or("no news")?);
        }
        if let Some(WorkerNews::Failed { reason, .. }) = news {
            return Ok(Err(reason));
        }
        if !matches!(news, Some(WorkerNews::Loaded { model: HELD, .. })) {
            return Err(format!("neither loaded nor failed: {news:?}").into());
        }
        Ok(Ok(total(&self.files).saturating_sub(before)))
    }

    fn ended(mut self) -> Tested {
        send(&mut self.to, &WorkerOrder::Bye)?;
        self.served.join().map_err(|_broke| "the worker broke off")??;
        Ok(())
    }
}

fn unchecked(kind: ModelKind, folder: &Path) -> Result<u64, Unfit> {
    let (files, never) = (Tallied::default(), Deadline::never());
    match kind {
        ModelKind::Embedding | ModelKind::Ranking => Package::open(&files, folder, Trust::Name, never).map(drop),
        ModelKind::Layout => LayoutPackage::open(&files, folder, Trust::Name, never).map(drop),
        ModelKind::Lines => LinesPackage::open(&files, folder, Trust::Name, never).map(drop),
        ModelKind::Reading => ReadingPackage::open(&files, folder, Trust::Name, never).map(drop),
        ModelKind::Describing => DescribingPackage::open(&files, folder, Trust::Name, never).map(drop),
    }?;
    Ok(total(&files))
}

fn whole_length(folder: &Path) -> io::Result<u64> {
    let mut total = 0_u64;
    for held in fs::read_dir(folder)? {
        let held = held?;
        let own = if held.file_type()?.is_dir() { whole_length(&held.path())? } else { held.metadata()?.len() };
        total = total.saturating_add(own);
    }
    Ok(total)
}

fn names(folder: &Path) -> io::Result<Vec<String>> {
    fs::read_dir(folder)?.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect()
}

fn spoil(file: &Path) -> io::Result<()> {
    let mut bytes = fs::read(file)?;
    if let Some(last) = bytes.last_mut() {
        *last ^= 1;
    }
    fs::write(file, bytes)
}

fn keep_time(file: &Path, change: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let before = fs::metadata(file)?.modified()?;
    change(file)?;
    File::options().write(true).open(file)?.set_modified(before)
}

fn assert_read_whole_once(kind: ModelKind, folder: &Path, listed: &str) -> Tested {
    let kept = tempfile::tempdir()?;
    let records = kept.path().join("checks");
    let unread = unchecked(kind, folder)?;
    let mut worker = Serving::begun(&records)?;
    let first = worker.loaded(kind, folder)??;
    assert_eq!(first, unread.saturating_add(whole_length(folder)?), "{kind:?}: the first load reads each file once");
    let record = whole_length(&records)?;
    for _again in 0..2 {
        assert_eq!(worker.loaded(kind, folder)??, unread.saturating_add(record), "{kind:?}: a later load reads less");
    }
    assert_eq!(names(&records)?.len(), 1);
    spoil(&folder.join(listed))?;
    let refused = worker.loaded(kind, folder)?.err().ok_or("a damaged package was loaded")?;
    assert!(refused.contains("but its contents hash to"), "{kind:?}: {refused}");
    assert_eq!(names(&records)?, Vec::<String>::new(), "{kind:?}");
    worker.ended()
}

#[test]
fn a_model_that_embeds_is_read_whole_at_its_first_load_alone() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    assert_read_whole_once(ModelKind::Embedding, &model_folder(&folder, &package), "graphs.gpu/model.onnx")
}

#[test]
fn a_layout_model_is_read_whole_at_its_first_load_alone() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let half = layout.package.files(Device::Gpu).graph;
    let listed = half.strip_prefix(layout.folder())?.to_string_lossy();
    assert_read_whole_once(ModelKind::Layout, &layout.folder(), &listed)
}

#[test]
fn a_model_of_lines_is_read_whole_at_its_first_load_alone() -> Tested {
    let lines = lines_bench()?;
    let detector = lines.package.pieces().detector;
    let name = detector.file_name().ok_or("a name")?.to_string_lossy();
    assert_read_whole_once(ModelKind::Lines, &lines.folder(), &name)
}

#[test]
fn a_reading_model_is_read_whole_at_its_first_load_alone() -> Tested {
    let reader = bench()?;
    let half = &reader.half.decoder;
    let listed = half.strip_prefix(reader.folder())?.to_string_lossy();
    assert_read_whole_once(ModelKind::Reading, &reader.folder(), &listed)
}

#[test]
fn a_describing_model_is_read_whole_at_its_first_load_alone() -> Tested {
    let describer = describer_bench()?;
    let half = describer.package.files(Device::Gpu).decoder;
    let listed = half.strip_prefix(describer.folder())?.to_string_lossy();
    assert_read_whole_once(ModelKind::Describing, &describer.folder(), &listed)
}

fn recording(records: Option<&Path>) -> Result<Talk, Box<dyn std::error::Error>> {
    let mut command = program()?;
    if let Some(records) = records {
        command.arg("--checks").arg(records);
    }
    Talk::of(command)
}

#[test]
fn a_load_that_fails_though_its_record_vouched_has_the_next_one_say_that_the_package_is_altered() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let (path, kept) = (model_folder(&folder, &package), tempfile::tempdir()?);
    let records = kept.path().join("checks");
    let mut worker = Serving::begun(&records)?;
    worker.loaded(ModelKind::Embedding, &path)??;
    let elsewhere = worker.asked(&loading(HELD, ModelKind::Embedding, &path, prepared_under(&path), 1))?;
    let refused = elsewhere.err().ok_or("a form ran whose provider is not there")?;
    assert!(refused.contains(RTX_PROVIDER), "{refused}");
    assert_eq!(names(&records)?.len(), 1, "a load that opened no package took its record");
    keep_time(&path.join("graphs.cpu").join("model.onnx"), |graph| {
        let length = usize::try_from(fs::metadata(graph)?.len()).map_err(io::Error::other)?;
        fs::write(graph, vec![0; length])
    })?;
    worker.files.stuck.store(true, Ordering::SeqCst);
    let stuck = worker.loaded(ModelKind::Embedding, &path)?.err().ok_or("a zeroed graph was loaded")?;
    let record = records.join(format!("{}.check", ContentHash::of(path.to_string_lossy().as_bytes())));
    let stays = format!(
        "; the record of the package's check could not be removed, so a load may believe it again: {}",
        Failure::Denied(record)
    );
    let unread = stuck.strip_suffix(&stays).ok_or_else(|| stuck.clone())?;
    worker.files.stuck.store(false, Ordering::SeqCst);
    let again = worker.loaded(ModelKind::Embedding, &path)?.err().ok_or("a zeroed graph was loaded")?;
    assert_eq!(again, unread);
    assert!(!again.contains("hash to"), "{again}");
    assert_eq!(names(&records)?, Vec::<String>::new());
    let altered = worker.loaded(ModelKind::Embedding, &path)?.err().ok_or("a zeroed graph was loaded")?;
    assert!(altered.contains("but its contents hash to"), "{altered}");
    worker.files.stuck.store(true, Ordering::SeqCst);
    let unrecorded = worker.loaded(ModelKind::Embedding, &path)?;
    assert_eq!(unrecorded, Err(altered), "a record that is not there was told to stay");
    worker.ended()
}

#[test]
fn the_program_records_a_check_in_the_folder_it_is_given_and_a_later_program_believes_it() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let (path, kept) = (model_folder(&folder, &package), tempfile::tempdir()?);
    let records = kept.path().join("checks");
    let recipe = path.join("package.json");
    let later = fs::metadata(&recipe)?.modified()?.checked_add(Duration::from_hours(1)).ok_or("an hour on")?;
    File::options().write(true).open(&recipe)?.set_modified(later)?;
    recording(Some(&records))?.loaded(HELD, ModelKind::Embedding, &path)?;
    assert!(!records.exists(), "a package newer than its check was recorded");
    age(&path, Duration::from_hours(2))?;
    recording(Some(&records))?.loaded(HELD, ModelKind::Embedding, &path)?;
    let named = names(&records)?;
    let own = ContentHash::of(path.to_string_lossy().as_bytes());
    assert_eq!(named, [format!("{own}.check")]);
    keep_time(&path.join("graphs.gpu").join("model.onnx"), spoil)?;
    recording(Some(&records))?.loaded(HELD, ModelKind::Embedding, &path)?;
    let unrecorded = recording(None)?.loaded(HELD, ModelKind::Embedding, &path);
    let refused = unrecorded.err().ok_or("a program without records believed one")?.to_string();
    assert!(refused.contains("but its contents hash to"), "{refused}");
    Ok(())
}

#[test]
fn a_check_that_cannot_be_recorded_is_told_once_with_its_package_and_the_model_loads() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let (path, kept) = (model_folder(&folder, &package), tempfile::tempdir()?);
    age(&path, Duration::from_hours(1))?;
    let taken = kept.path().join("checks");
    fs::write(&taken, b"a file where the folder should be")?;
    let mut talk = recording(Some(&taken))?;
    let told = talk.asked(&loading(HELD, ModelKind::Embedding, &path, graph_form(), 0))?;
    let reason = Failure::Exists(taken.clone()).to_string();
    assert_eq!(told, WorkerNews::Unrecorded { package: path.to_string_lossy().into_owned(), reason });
    let landed = talk.hear()?;
    assert!(matches!(landed, WorkerNews::Loaded { model: HELD, .. }), "{landed:?}");
    let ended = talk.finish()?;
    assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
    assert_eq!(fs::read(&taken)?, b"a file where the folder should be");
    Ok(())
}

#[test]
fn a_package_that_was_read_again_and_is_whole_is_not_read_a_second_time_on_that_day() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let (path, kept, files) = (model_folder(&folder, &package), tempfile::tempdir()?, Tallied::default());
    age(&path, Duration::from_hours(1))?;
    let records = CheckRecords {
        folder: kept.path().to_owned(),
        calendar: machine_calendar(),
        told: Box::new(|place, failure| assert_eq!(Some(failure), None, "{}", place.display())),
    };
    Package::open(&files, &path, Trust::Recorded(&records), Deadline::never())?;
    age(kept.path(), RECHECK_AFTER)?;
    let read_again = || -> Result<u64, Failure> {
        let before = total(&files);
        let rechecking = Rechecking { files: &files, records: &records, pace: &Deadline::never };
        rechecking.run(&mut |altered| assert_eq!(altered.why, ""))?;
        Ok(total(&files).saturating_sub(before))
    };
    let (first, second) = (read_again()?, read_again()?);
    assert!(first > second, "{first} and then {second} bytes");
    Ok(())
}
