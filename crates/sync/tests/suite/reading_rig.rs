use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{Scope, ScopedJoinHandle};
use std::time::Duration;

use sift_convert::Converter;
use sift_core::hash::{ContentHash, Hashing};
use sift_core::held::locked;
use sift_core::time::Clock;
use sift_encode::Decoder;
use sift_encode::Encoder;
use sift_encode::paging::PageModels;
use sift_proto::calls::OutlinedRegion;
use sift_proto::page::Picture;
use sift_proto::reading::SCAN_LONGEST;
use sift_store::clock::SystemClock;
use sift_store::pages::readings_of;
use sift_store::readings::PictureAsked;
use sift_store::records::{PageOutcome, PageRecord};
use sift_store::totals::PageSum;
use sift_sync::lent::Lent;
use sift_sync::report::{RecallCause, Skipped};
use sift_sync::source::Source;
use sift_sync::{
    AgentLosses, FilesLeft, Heard, HeldBack, NamedFiles, PageReaders, PagesAtWork, PagesEntered, Plan, ReaderGiven,
    ReadingEnd, ReadingModels, ReadingTold, Report, watched,
};
use sift_testkit::clock::{Occurrence, until};
use sift_testkit::converter::{ConverterFake, lay};
use sift_testkit::drawer::{DrawerFake, drawers};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::reader::{PageLot, ReaderFake, being_written, page_name, pictured, reading_model, whole};
use sift_testkit::recall::{LineRecall, reading_recall_of};
use sift_testkit::tree::Tree;

use crate::losing::{LosingDecoder, LosingOutliner, WorkerCalls};
use crate::nested::{Tested, outer};
use crate::paged::scan;
use crate::support::plan;

const ROWS: usize = 3;
const MARK: &str = "~ ";

pub(crate) struct Titling<'a> {
    pub(crate) label: &'a str,
    pub(crate) title: &'a str,
    pub(crate) body: &'a str,
}

pub(crate) struct ModelHandles {
    fake: Arc<ReaderFake>,
    recall: Arc<LineRecall>,
    pub(crate) outliner: Arc<LosingOutliner>,
    pub(crate) decoder: Arc<LosingDecoder>,
    models: Arc<PageModels>,
    calls: Arc<WorkerCalls>,
}

impl ModelHandles {
    fn describing(self) -> Self {
        let describer: Arc<dyn Decoder> = Arc::<LosingDecoder>::clone(&self.decoder);
        let (outliner, reader) = (Arc::clone(&self.models.outliner), Arc::clone(&self.models.reader));
        let models = Arc::new(PageModels { outliner, reader, describer: Some(describer), lined: false });
        Self { models, ..self }
    }

    pub(crate) fn writing_through(self, reader: Arc<dyn Decoder>) -> Self {
        let outliner = Arc::clone(&self.models.outliner);
        let models = Arc::new(PageModels { outliner, reader, describer: None, lined: true });
        Self { models, ..self }
    }

    pub(crate) fn of(places: usize) -> Self {
        let fake = Arc::new(ReaderFake::with(places));
        let calls = WorkerCalls::of(&fake);
        let outliner = Arc::new(LosingOutliner::over(&calls));
        let seen = Arc::<LosingOutliner>::clone(&outliner);
        let decoder = Arc::new(LosingDecoder::over(&calls));
        let reader = Arc::<LosingDecoder>::clone(&decoder);
        let models = Arc::new(PageModels { outliner: seen, reader, describer: None, lined: true });
        Self { fake, recall: Arc::default(), outliner, decoder, models, calls }
    }

    pub(crate) const fn fake(&self) -> &Arc<ReaderFake> {
        &self.fake
    }

    fn forget(&self) {
        self.calls.forget();
    }

    pub(crate) fn let_go(&self, file: &str, number: u32) {
        let page = page_name(file, number);
        until(|| self.fake.asked(0).contains(&page) || being_written(&self.fake, 0).contains(&page));
        self.calls.let_go(file, number);
    }

    pub(crate) fn end_after<T>(&self, lay: impl FnOnce() -> T) -> T {
        self.calls.end_after(lay)
    }

    pub(crate) fn headed(&self, name: &str, heading: &Titling<'_>) {
        let region = |label: &str, corners, text: &str| OutlinedRegion {
            label: label.to_owned(),
            corners,
            text: text.to_owned(),
            owed: None,
        };
        let title = region(heading.label, [0.0, 0.0, 4.0, 0.0, 4.0, 2.0, 0.0, 2.0], heading.title);
        let body = region("text", [0.0, 2.0, 4.0, 2.0, 4.0, 4.0, 0.0, 4.0], heading.body);
        self.fake.regions(name, vec![title, body]);
    }

    pub(crate) fn end(&self) {
        self.end_after(|| {});
    }

    pub(crate) const fn recall(&self) -> &Arc<LineRecall> {
        &self.recall
    }
}

pub(crate) struct ReadingRig {
    pub(crate) kit: Kit,
    pub(crate) converter: Arc<ConverterFake>,
    pub(crate) drawer: Arc<DrawerFake>,
    pub(crate) line: Arc<ModelHandles>,
    pub(crate) model: ContentHash,
    pub(crate) heard: Mutex<Vec<PagesAtWork>>,
    pub(crate) page_losses: Mutex<Vec<Option<AgentLosses>>>,
    pub(crate) links_lost: AtomicU64,
    pub(crate) words: Arc<Mutex<Vec<Report>>>,
    pub(crate) settled: Mutex<Vec<Report>>,
    pub(crate) unread: Option<String>,
    pub(crate) encoder: Option<Lent<dyn Encoder>>,
    pub(crate) looks: AtomicUsize,
    pub(crate) most_looks: usize,
    pub(crate) side_by_side: usize,
    pub(crate) every: Duration,
    pub(crate) segment_rows: usize,
}

pub(crate) type Read = Result<Report, String>;

pub(crate) fn reading_rig(places: usize) -> Tested<ReadingRig> {
    ReadingRig::timed(places, Arc::new(SystemClock::default()))
}

pub(crate) fn begun<'s>(scope: &'s Scope<'s, '_>, rig: &'s ReadingRig) -> ScopedJoinHandle<'s, Read> {
    scope.spawn(|| rig.read().map_err(|failure| failure.to_string()))
}

pub(crate) fn ended(reading: ScopedJoinHandle<'_, Read>) -> Read {
    reading.join().unwrap_or_else(|_broke| Err("the sync broke".to_owned()))
}

pub(crate) fn describing_rig(places: usize) -> Tested<ReadingRig> {
    Ok(ReadingRig { line: Arc::new(ModelHandles::of(places).describing()), ..reading_rig(places)? })
}

impl ReadingRig {
    pub(crate) fn timed(places: usize, clock: Arc<dyn Clock>) -> Tested<Self> {
        let mut kit = Kit::timed(clock)?;
        let converter = Arc::new(ConverterFake::new());
        converter.supporting("aa", "alpha", 1);
        converter.supporting("bb", "beta", 1);
        let held: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&converter);
        kit.converter = Some(held);
        Ok(Self {
            kit,
            converter,
            drawer: Arc::new(DrawerFake::default()),
            line: Arc::new(ModelHandles::of(places)),
            model: reading_model(),
            heard: Mutex::default(),
            page_losses: Mutex::default(),
            links_lost: AtomicU64::default(),
            words: Arc::default(),
            settled: Mutex::default(),
            unread: None,
            encoder: None,
            looks: AtomicUsize::default(),
            most_looks: usize::MAX,
            side_by_side: 1,
            every: Duration::from_millis(1),
            segment_rows: ROWS,
        })
    }

    pub(crate) fn scanned(&self, name: &str, pages: u32) -> Tested {
        let numbers: Vec<u32> = (1..=pages).collect();
        let own = name.rsplit_once('/').map_or(name, |(_, own)| own);
        lay(&self.converter, own, vec![scan(outer(&format!("cover of {name}")), pages, &numbers)]);
        self.kit.tree.put(name, &format!("the bytes of {name}"));
        self.readable(name, pages)
    }

    pub(crate) fn readable(&self, name: &str, pages: u32) -> Tested {
        for number in 1..=pages {
            self.lot(name, number, PageLot::Read(whole(&format!("{name} text {number}"))))?;
        }
        Ok(())
    }

    pub(crate) fn holding(&self, name: &str, pages: &[u32]) -> Tested {
        for number in pages {
            self.lot(name, *number, PageLot::Held(whole(&format!("{name} text {number}"))))?;
        }
        Ok(())
    }

    pub(crate) fn pages_finished(&self) -> u64 {
        locked(&self.heard).last().map_or(0, |at_work| at_work.finished)
    }

    pub(crate) fn lot(&self, name: &str, number: u32, lot: PageLot) -> Tested {
        self.line.fake().page(name, number, lot).map(drop).map_err(|_damaged| "a picture of a page".into())
    }

    pub(crate) fn readers(&self) -> PageReaders {
        let models = || ReadingModels { models: Arc::clone(&self.line.models), identity: self.model };
        PageReaders {
            reading: self.unread.clone().map_or_else(|| ReaderGiven::Ready(models()), |why| ReaderGiven::Unfit { why }),
            longest: SCAN_LONGEST,
            recall: reading_recall_of(self.line.recall()),
            drawers: drawers(&self.drawer, self.side_by_side),
        }
    }

    pub(crate) fn read(&self) -> Tested<Report> {
        self.read_from(Arc::<Tree>::clone(&self.kit.tree))
    }

    pub(crate) fn read_from(&self, source: Arc<dyn Source>) -> Tested<Report> {
        self.line.forget();
        let planned = Plan {
            converter: self.kit.converter.clone(),
            readers: Some(self.readers()),
            encoder: self.encoder.clone(),
            ..plan(self.segment_rows, self.every)
        };
        let lost = AtomicBool::new(false);
        let hear = |heard| match heard {
            Heard::Words(report) => locked(&self.words).push(*report),
            Heard::AllButPages(report) => locked(&self.settled).push(*report),
            Heard::Pages(at_work) => locked(&self.heard).push(at_work),
            Heard::Readings(_) => {}
            Heard::PageLosses(losses) => locked(&self.page_losses).push(losses),
            Heard::LinkLost => drop(self.links_lost.fetch_add(1, Ordering::SeqCst)),
            Heard::Losses(losses) => drop(lost.fetch_or(losses.is_some(), Ordering::SeqCst)),
            Heard::Stages(_) => {
                let looks = self.looks.fetch_add(1, Ordering::SeqCst);
                if looks >= self.most_looks {
                    break_off_a_sync_without_end(looks);
                }
            }
        };
        let report = watched(&self.kit.pool, &self.kit.collection, source, planned, &hear)?;
        if lost.load(Ordering::SeqCst) { Err("passages were lost at the encoder".into()) } else { Ok(report) }
    }

    pub(crate) fn reopened(self, files: &Arc<Memory>) -> Tested<Self> {
        let converter = self.kit.converter.clone();
        let mut kit = self.kit.again(files)?;
        kit.converter = converter;
        Ok(Self { kit, ..self })
    }
}

pub(crate) fn restarted(rig: ReadingRig) -> Tested<ReadingRig> {
    let files = Arc::new(rig.kit.files.faults.restarted());
    rig.reopened(&files)
}

pub(crate) fn text(rig: &ReadingRig, path: &str) -> Tested<String> {
    Ok(rig.kit.read(&format!("kit/{path}"), 1 << 20)?.text)
}

pub(crate) fn texts(rig: &ReadingRig, path: &str) -> Tested<Vec<String>> {
    Ok(text(rig, path)?.lines().filter_map(|line| line.strip_prefix(MARK)).map(str::to_owned).collect())
}

pub(crate) fn records(rig: &ReadingRig, path: &str) -> Tested<Vec<PageRecord>> {
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let entry = snapshot.catalog().get(io, path)?.ok_or("the document is not in the catalog")?;
    Ok(snapshot.pages().records(io, entry.state.content().ok_or("the document holds no content")?)?)
}

pub(crate) fn refusals(rig: &ReadingRig, path: &str) -> Tested<Vec<String>> {
    let told = |record: PageRecord| match record.outcome {
        PageOutcome::Refused { reason, .. } => Some(format!("{}: {reason}", record.key.page)),
        PageOutcome::Read { .. } | PageOutcome::Owed { .. } => None,
    };
    Ok(records(rig, path)?.into_iter().filter_map(told).collect())
}

pub(crate) fn listed(rig: &ReadingRig) -> PageSum {
    rig.kit.collection.snapshot().manifest().listed
}

pub(crate) fn held(rig: &ReadingRig) -> Tested<Vec<String>> {
    let (snapshot, mut paths) = (rig.kit.collection.snapshot(), Vec::new());
    snapshot.holds().paths(rig.kit.collection.working(), &mut |held| {
        paths.push(held.path);
        Ok(true)
    })?;
    Ok(paths)
}

pub(crate) fn asked(rig: &ReadingRig) -> Vec<String> {
    rig.line.fake().asked(0)
}

pub(crate) const fn all(read: u64) -> PagesEntered {
    PagesEntered { read, cut: 0, refused: 0 }
}

pub(crate) const fn back(documents: u64, pages_left: u64) -> HeldBack {
    HeldBack { documents, pages_left }
}

pub(crate) fn named(files: &[&str]) -> NamedFiles {
    let named: BTreeSet<String> = files.iter().map(|file| (*file).to_owned()).collect();
    NamedFiles { count: u64::try_from(files.len()).unwrap_or(0), named }
}

pub(crate) const CHANGED: &str = "changed while it was read: sync again";

pub(crate) fn left_unread(path: &str, reason: &str) -> FilesLeft {
    let named = BTreeSet::from([Skipped { path: path.to_owned(), reason: reason.to_owned() }]);
    FilesLeft { count: 1, named }
}

pub(crate) fn failed(why: &str) -> ReadingEnd {
    ReadingEnd::Failed(why.to_owned())
}

fn break_off_a_sync_without_end(looks: usize) {
    std::panic::resume_unwind(Box::new(format!("the sync does not end: it looked {looks} times")));
}

pub(crate) const fn recalled() -> ReadingEnd {
    ReadingEnd::Recalled(RecallCause::Yielded)
}

pub(crate) fn why_it_failed(told: &ReadingTold) -> &str {
    if let Some(ReadingEnd::Failed(why)) = &told.ended { why } else { "" }
}

pub(crate) const fn sum(documents: u64, pages: u64) -> PageSum {
    PageSum { documents, pages }
}

pub(crate) fn pages_of(name: &str, numbers: impl IntoIterator<Item = u32>) -> Vec<String> {
    numbers.into_iter().map(|number| page_name(name, number)).collect()
}

pub(crate) fn texts_of(name: &str, numbers: impl IntoIterator<Item = u32>) -> Vec<String> {
    numbers.into_iter().map(|number| format!("{name} text {number}")).collect()
}

pub(crate) fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort_unstable();
    names
}

pub(crate) fn picture_of(file: &str, number: u32) -> Tested<Picture> {
    pictured(file, number).map_err(|_damaged| "a picture of a page".into())
}

pub(crate) fn hash_shown(picture: &Picture) -> ContentHash {
    let mut hashing = Hashing::default();
    hashing.add(&picture.width().to_le_bytes());
    hashing.add(picture.pixels());
    hashing.done()
}

pub(crate) fn stored(rig: &ReadingRig, file: &str, numbers: impl IntoIterator<Item = u32>) -> Tested<BTreeSet<String>> {
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let mut read = BTreeSet::new();
    for number in numbers {
        let picture = hash_shown(&picture_of(file, number)?);
        let done = readings_of(snapshot.pages(), io, &PictureAsked { picture, readers: rig.model })?;
        if done.len() == 2 {
            read.insert(page_name(file, number));
        }
    }
    Ok(read)
}

pub(crate) fn until_all_arrived(rig: &ReadingRig) -> Occurrence {
    let words = Arc::clone(&rig.words);
    Box::new(move || until(|| !locked(&words).is_empty()))
}
