use std::io::{self, PipeReader, PipeWriter};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::page::DecoderTask;
use sift_core::time::{Clock, Moment};
use sift_infer::session::Breakdown;
use sift_infer::work::pictures::{PictureFault, PictureJob, PictureMaking, PictureMeans, PictureWork};
use sift_infer::work::serving::{NewsOut, WorkerMeans, serve};
use sift_infer::work::window::MOST_PICTURES_HELD;
use sift_proto::calls::{CallWork, CropAsked};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_sched::pool::cores;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::runtime::shared;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::decoder::crop;
use crate::layout_package::{LayoutBench, layout_bench};
use crate::line_package::{LinesBench, lines_bench};
use crate::reading_decoder::{Bench, bench};
use crate::talk::{HELD, called, graph_form, hello, loading};

const LINES: u32 = 2;
const BESIDE: u32 = 3;
const GATED_FROM: u64 = 100;
const PATIENCE: Duration = Duration::from_secs(8);
const NO_THREAD: &str = "no more threads";
const NEVER: usize = usize::MAX;
const A_REST: Duration = Duration::from_millis(1);

#[derive(Default)]
struct Standing {
    still: Still,
    never: Latch,
}

impl Clock for Standing {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, _span: Duration) {
        assert!(self.never.closed_after(A_REST), "nothing opens this latch");
    }
}

type Threads = Arc<Mutex<Vec<JoinHandle<()>>>>;

struct Worker {
    to: Option<PipeWriter>,
    from: PipeReader,
    served: JoinHandle<io::Result<()>>,
    threads: Threads,
}

fn started_but_for(fails_at: usize, threads: &Threads, work: PictureWork) -> io::Result<()> {
    let mut threads = locked(threads);
    if threads.len().saturating_add(1) == fails_at {
        return Err(io::Error::other(NO_THREAD));
    }
    threads.push(std::thread::Builder::new().spawn(work)?);
    drop(threads);
    Ok(())
}

impl Worker {
    fn begun(fails_at: usize, make: PictureMaking) -> Result<Self, Box<dyn std::error::Error>> {
        let (input, to) = io::pipe()?;
        let (from, output) = io::pipe()?;
        let clock: Arc<dyn Clock> = Arc::new(Standing::default());
        let threads = Threads::default();
        let begun = Arc::clone(&threads);
        let means = WorkerMeans {
            runtime: shared()?.clone(),
            providers: PathBuf::from("providers"),
            files: Arc::new(Disk::from(Arc::clone(&clock))),
            clock,
            checks: None,
            out: Arc::new(NewsOut::new(Box::new(output))),
            pictures: PictureMeans { start: Arc::new(move |work| started_but_for(fails_at, &begun, work)), make },
        };
        let served = std::thread::spawn(move || serve(input, means));
        Ok(Self { to: Some(to), from, served, threads })
    }

    fn tell(&mut self, order: &WorkerOrder) -> io::Result<()> {
        self.to.as_mut().map_or_else(|| Err(io::Error::other("the input is closed")), |to| send(to, order))
    }

    fn hear(&mut self) -> Result<Option<WorkerNews>, Box<dyn std::error::Error>> {
        loop {
            let news = receive::<WorkerNews>(&mut self.from)?;
            if !matches!(news, Some(WorkerNews::Sign(_))) {
                return Ok(news);
            }
        }
    }

    fn loads(&mut self, asked: &Asked<'_>) -> Tested {
        for load in asked.loads() {
            self.tell(&load)?;
            let news = self.hear()?;
            assert!(matches!(news, Some(WorkerNews::Loaded { .. })), "{news:?}");
        }
        Ok(())
    }

    fn heard_until(
        &mut self,
        last: impl Fn(&WorkerNews) -> bool,
    ) -> Result<Vec<WorkerNews>, Box<dyn std::error::Error>> {
        let mut heard = Vec::new();
        while let Some(news) = self.hear()? {
            let over = last(&news);
            if matches!(news, WorkerNews::Waits { .. } | WorkerNews::Turned { waits: true, .. }) && !over {
                self.tell(&WorkerOrder::Turn { model: HELD })?;
            }
            heard.push(news);
            if over {
                break;
            }
        }
        Ok(heard)
    }

    fn ended(self) -> Result<io::Result<()>, Box<dyn std::error::Error>> {
        let Self { to, served, threads, .. } = self;
        drop(to);
        let ended = served.join().map_err(|_broke| "the worker broke off")?;
        let threads = std::mem::take(&mut *locked(&threads));
        for thread in threads {
            thread.join().map_err(|_broke| "a thread that prepared a picture broke off")?;
        }
        Ok(ended)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pages,
    Unlined,
    Crops,
}

struct Benches {
    layout: LayoutBench,
    lines: LinesBench,
    reading: Bench,
}

#[derive(Clone, Copy)]
struct Asked<'a> {
    kind: Kind,
    model: u32,
    benches: &'a Benches,
}

impl Benches {
    fn begun() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self { layout: layout_bench(PLAN_SIDE, CellScores::Varied)?, lines: lines_bench()?, reading: bench()? })
    }

    const fn asked(&self, kind: Kind) -> Asked<'_> {
        Asked { kind, model: HELD, benches: self }
    }
}

impl Asked<'_> {
    fn loads(&self) -> Vec<WorkerOrder> {
        let Benches { layout, lines, reading } = self.benches;
        match self.kind {
            Kind::Pages | Kind::Unlined => vec![
                loading(LINES, ModelKind::Lines, &lines.folder(), graph_form(), 0),
                loading(self.model, ModelKind::Layout, &layout.folder(), graph_form(), 0),
            ],
            Kind::Crops => vec![loading(self.model, ModelKind::Reading, &reading.folder(), graph_form(), 1)],
        }
    }

    fn call(&self, id: u64) -> Result<WorkerOrder, Box<dyn std::error::Error>> {
        let picture = crop(id, [40, 24])?;
        let work = match self.kind {
            Kind::Pages => CallWork::Outline { pages: vec![picture], lines: Some(LINES) },
            Kind::Unlined => CallWork::Outline { pages: vec![picture], lines: None },
            Kind::Crops => CallWork::Read { crops: vec![CropAsked { task: DecoderTask::Text, picture }] },
        };
        Ok(called(id, self.model, work))
    }
}

const fn call_of(job: &PictureJob) -> u64 {
    match job {
        PictureJob::Page(job) => job.call(),
        PictureJob::Crop(job) => job.call,
    }
}

fn gated(gate: &Arc<Latch>, from: u64, begun: &Arc<AtomicUsize>) -> PictureMaking {
    let (gate, begun, sound) = (Arc::clone(gate), Arc::clone(begun), PictureMeans::threads().make);
    Arc::new(move |job| {
        begun.fetch_add(1, Ordering::SeqCst);
        assert!(call_of(&job) < from || !gate.closed_after(PATIENCE), "the gate stayed closed");
        sound(job)
    })
}

fn settled(news: &[WorkerNews]) -> Vec<u64> {
    let call = |one: &WorkerNews| {
        if let WorkerNews::Refused { call, .. } = one {
            return Some(*call);
        }
        if let WorkerNews::Answer(answer) = one { Some(answer.id) } else { None }
    };
    news.iter().filter_map(call).collect()
}

#[test]
fn a_worker_that_cannot_start_a_thread_for_a_picture_ends_with_that_error_and_settles_no_call_twice() -> Tested {
    let benches = Benches::begun()?;
    let (admitted, looked_at, landed) = (1, 2, cores().saturating_add(1));
    for (fails_at, pages, kind) in
        [(admitted, 1, Kind::Pages), (looked_at, 1, Kind::Pages), (landed, landed, Kind::Unlined)]
    {
        let asked = benches.asked(kind);
        let gate = Arc::new(Latch::default());
        let mut worker = Worker::begun(fails_at, gated(&gate, 1, &Arc::default()))?;
        worker.loads(&asked)?;
        for call in 1..=u64::try_from(pages)? {
            worker.tell(&asked.call(call)?)?;
        }
        gate.release();
        let mut told = settled(&worker.heard_until(|_| false)?);
        let ended = worker.ended()?.map_err(|error| error.to_string());
        assert_eq!(ended, Err(NO_THREAD.to_owned()), "the start {fails_at}");
        let count = told.len();
        told.sort_unstable();
        told.dedup();
        assert!(told.len() == count && count < pages, "{told:?} of {pages} were settled, the start {fails_at} failed");
    }
    Ok(())
}

#[test]
fn a_worker_that_ends_while_pictures_are_prepared_waits_for_none_of_them() -> Tested {
    let benches = Benches::begun()?;
    let asked = benches.asked(Kind::Pages);
    for bye in [true, false] {
        let (gate, begun) = (Arc::new(Latch::default()), Arc::new(AtomicUsize::new(0)));
        let mut worker = Worker::begun(NEVER, gated(&gate, 1, &begun))?;
        worker.loads(&asked)?;
        for call in 1..=3 {
            worker.tell(&asked.call(call)?)?;
        }
        until(|| begun.load(Ordering::SeqCst) == 3);
        if bye {
            worker.tell(&WorkerOrder::Bye)?;
        }
        drop(worker.to.take());
        until(|| worker.served.is_finished());
        assert_eq!(locked(&worker.threads).iter().filter(|thread| thread.is_finished()).count(), 0);
        gate.release();
        assert_eq!(worker.hear()?, None, "a picture that was still prepared was told of");
        worker.ended()??;
    }
    Ok(())
}

#[test]
fn a_preparation_that_fails_and_one_that_breaks_are_each_one_refusal_and_the_worker_goes_on() -> Tested {
    let benches = Benches::begun()?;
    for asked in [Kind::Pages, Kind::Crops].map(|kind| benches.asked(kind)) {
        let sound = PictureMeans::threads().make;
        let make: PictureMaking = Arc::new(move |job| {
            let call = call_of(&job);
            assert_ne!(call, 2, "a fault of its own");
            if call == 1 { Err(PictureFault::Unfit(Breakdown::Misread { word: 3 })) } else { sound(job) }
        });
        let mut worker = Worker::begun(NEVER, make)?;
        worker.loads(&asked)?;
        let mut reasons = Vec::new();
        for call in [1, 2] {
            worker.tell(&asked.call(call)?)?;
            let Some(WorkerNews::Refused { call: of, reason }) = worker.hear()? else {
                return Err("no refusal".into());
            };
            assert_eq!(of, call);
            reasons.push(reason);
        }
        assert_eq!(reasons.first(), Some(&Breakdown::Misread { word: 3 }.to_string()));
        assert!(reasons.last().is_some_and(|reason| reason.contains("a fault of its own")), "{reasons:?}");
        worker.tell(&asked.call(3)?)?;
        let heard = worker.heard_until(|news| matches!(news, WorkerNews::Answer(_)))?;
        assert_eq!(settled(&heard), [3]);
        worker.tell(&hello())?;
        let rest = worker.heard_until(|news| matches!(news, WorkerNews::Greeted { .. }))?;
        assert_eq!(settled(&rest), Vec::<u64>::new());
        worker.ended()??;
    }
    Ok(())
}

#[test]
fn a_worker_holds_so_many_pictures_for_each_model_prepared_or_not_and_refuses_the_next() -> Tested {
    let most = u64::try_from(MOST_PICTURES_HELD)?;
    let benches = Benches::begun()?;
    for asked in [Kind::Pages, Kind::Crops].map(|kind| benches.asked(kind)) {
        let (gate, begun) = (Arc::new(Latch::default()), Arc::new(AtomicUsize::new(0)));
        let mut worker = Worker::begun(NEVER, gated(&gate, GATED_FROM, &begun))?;
        worker.loads(&asked)?;
        worker.loads(&Asked { model: BESIDE, ..asked })?;
        for call in 1..GATED_FROM {
            worker.tell(&asked.call(call)?)?;
        }
        until(|| wide(begun.load(Ordering::SeqCst)) == GATED_FROM - 1);
        for call in GATED_FROM..=most + 1 {
            worker.tell(&asked.call(call)?)?;
        }
        for call in most + 2..2 * most {
            worker.tell(&Asked { model: BESIDE, ..asked }.call(call)?)?;
        }
        worker.tell(&hello())?;
        let mut heard = Vec::new();
        while !matches!(heard.last(), Some(WorkerNews::Greeted { .. })) {
            heard.push(worker.hear()?.ok_or("the worker ended")?);
        }
        let reason = "the worker holds more pictures than its agent may send ahead".to_owned();
        let refusal = WorkerNews::Refused { call: most + 1, reason };
        assert_eq!(heard.iter().filter(|news| !matches!(news, WorkerNews::Waits { .. })).count(), 2, "{heard:?}");
        assert!(heard.contains(&refusal), "{heard:?}");
        gate.release();
        worker.ended()??;
    }
    Ok(())
}
