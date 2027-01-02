use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ort::environment::Environment;
use ort::ep::{CPU, CUDA, ExecutionProviderDispatch, TensorRT};
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::value::TensorRef;

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_core::time::{Clock, Deadline};
use sift_model::formula::{Formula, MASK_INPUT, TOKEN_INPUT};
use sift_model::libraries::ModelRoute;
use sift_model::package::Package;
use sift_model::prepared_record::libraries_hash;
use sift_model::prepared_rows::{FullCalls, PreparedRows};
use sift_model::prepared_shapes::{CallsFilled, GraphTaken, ranged};
use sift_model::profile::{Profile, fewest_tokens};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;
use sift_proto::lengths::RowLengths;
use sift_sched::pool::Lost;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::session::opening::PartSession;
use crate::session::padding::{Bounds, RowsShape, padded, require_sound};
use crate::session::plugged::MadeOnce;
use crate::session::provider::{GraphAsked, GraphProvider, RtxProvider, recording};
use crate::session::seating::SeatFault;
use crate::session::shapes_met::AsideTold;
use crate::session::vectors::finite;

pub mod padding;
pub mod plugged;
pub mod shapes_met;
pub mod seating;
pub mod folding;
mod wording;
mod vectors;
pub mod provider;
pub mod opening;
pub mod decoding;
pub mod viewing;
pub mod reseating;
pub mod outlining;
pub mod lining;
pub mod rungs;
pub mod staffing;
mod providers;
mod verify;
mod levels;
pub(crate) mod ranking;
mod bare;
mod routing;

pub(crate) use bare::bare;
pub use providers::check_provider;
pub use routing::{Preparing, RowSessions, RowsPreparing, SearchSessions, ShapesMade};
pub(crate) use vectors::{meaningless, scoreless, unsound};
pub(crate) use verify::{answers, verify};

#[derive(Clone, Copy)]
pub(crate) struct Shaping<'a> {
    pub(crate) record: Option<&'a Path>,
    pub(crate) kernels: Option<&'a Path>,
    pub(crate) profile: Profile,
}

const ENVIRONMENT: &str = "sift";
const DEFAULT_THREADS: usize = 1;
const CONTEXT_FILE: &str = "context.onnx";

#[derive(Debug)]
pub enum Breakdown {
    Library { path: PathBuf, cause: String },
    Runtime(String),
    Empty,
    Shape(String),
    Reference { cosine: f64, bound: f64 },
    Score { gap: f64, bound: f64 },
    Number,
    Length,
    Long { tokens: usize, most: usize },
    Unknown { id: u32, known: u32 },
    Picture { width: usize, height: usize },
    Misread { word: usize },
    Mislaid { place: usize },
    Seating(SeatFault),
    Unprepared(Lost),
    Unrecorded(Unfit),
    Anew { why: String, fault: Box<Self> },
    Uncompared { fault: Box<Self>, failure: Failure },
    Unranked,
    Unembedded,
    Crowd { rows: usize, most: usize },
}

impl std::error::Error for Breakdown {}

impl Breakdown {
    #[must_use]
    pub const fn harmless(&self) -> bool {
        let asked = matches!(self, Self::Empty | Self::Long { .. } | Self::Unknown { .. } | Self::Picture { .. });
        asked || matches!(self, Self::Unranked | Self::Unembedded | Self::Crowd { .. })
    }

    #[must_use]
    pub const fn disproves(&self) -> bool {
        let compared =
            matches!(self, Self::Reference { .. } | Self::Score { .. } | Self::Unrecorded(Unfit::Part { .. }));
        compared || matches!(self, Self::Misread { .. } | Self::Mislaid { .. } | Self::Number | Self::Length)
    }
}

impl From<std::io::Error> for Breakdown {
    fn from(error: std::io::Error) -> Self {
        Self::Runtime(error.to_string())
    }
}

fn fault<E: fmt::Display>(error: E) -> Breakdown {
    Breakdown::Runtime(error.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Provider {
    TensorRt,
    Cuda,
    Cpu,
}

#[derive(Clone, Copy)]
struct RoutePlan {
    route: ModelRoute,
    providers: &'static [Provider],
    optimisation: GraphOptimizationLevel,
    threads: bool,
}

const TENSORRT_PLAN: RoutePlan = RoutePlan {
    route: ModelRoute::TensorRt,
    providers: &[Provider::TensorRt, Provider::Cuda],
    optimisation: GraphOptimizationLevel::Disable,
    threads: false,
};

const RTX_PLAN: RoutePlan =
    RoutePlan { route: ModelRoute::Rtx, providers: &[], optimisation: GraphOptimizationLevel::Level3, threads: false };

const CPU_PLAN: RoutePlan = RoutePlan {
    route: ModelRoute::Cpu,
    providers: &[Provider::Cpu],
    optimisation: GraphOptimizationLevel::Level3,
    threads: true,
};

#[derive(Clone)]
pub struct Runtime {
    environment: Environment,
    library: PathBuf,
    providers: PathBuf,
    libraries: MadeOnce<ContentHash>,
    provider: Arc<dyn GraphProvider>,
    told: AsideTold,
    threads: usize,
    files: Arc<dyn Files>,
    clock: Arc<dyn Clock>,
}

impl Runtime {
    pub fn open(library: &Path) -> Result<Self, Breakdown> {
        let refused = |cause: String| Breakdown::Library { path: library.to_owned(), cause };
        let builder = ort::init_from(library).map_err(|error| refused(error.to_string()))?;
        let environment = builder.with_name(ENVIRONMENT).with_telemetry(false).build().map_err(fault)?;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
        let files: Arc<dyn Files> = Arc::new(Disk::from(Arc::clone(&clock)));
        let providers = library.parent().unwrap_or_else(|| Path::new(".")).to_owned();
        let library = library.to_owned();
        let (libraries, told, threads) = (MadeOnce::default(), AsideTold::default(), DEFAULT_THREADS);
        let provider = Arc::new(RtxProvider::default());
        Ok(Self { environment, library, providers, libraries, provider, told, threads, files, clock })
    }

    #[must_use]
    pub fn staffed(&self, threads: usize) -> Self {
        Self { threads, ..self.clone() }
    }

    #[must_use]
    pub fn telling(&self, told: &AsideTold) -> Self {
        Self { told: told.clone(), ..self.clone() }
    }

    #[must_use]
    pub fn provided(&self, folder: &Path, provider: Arc<dyn GraphProvider>) -> Self {
        Self { providers: folder.to_owned(), libraries: MadeOnce::default(), provider, ..self.clone() }
    }

    fn attached(
        &self,
        builder: SessionBuilder,
        kernels: &Path,
        taken: &GraphTaken,
    ) -> Result<SessionBuilder, Breakdown> {
        let (environment, providers) = (&self.environment, self.providers.as_path());
        self.provider.attached(builder, &GraphAsked { environment, providers, kernels, taken })
    }

    pub fn engine(&self, package: &Package, rung: &Path) -> Result<Session, Breakdown> {
        routing::engine_at(self, package, &rung.join(CONTEXT_FILE))
    }

    pub fn prepared(&self, package: &Package, asked: &RowsPreparing<'_>) -> Result<RowSessions, Breakdown> {
        routing::rtx(self, package, asked)
    }

    pub fn libraries(&self, deadline: Deadline) -> Result<ContentHash, Breakdown> {
        self.libraries.once(|| {
            let found = libraries_hash(self.files.as_ref(), &self.library, &self.providers, deadline);
            found.map_err(|failure| Breakdown::Unrecorded(Unfit::Unreadable(failure)))
        })
    }

    pub fn processor(&self, package: &Package) -> Result<Session, Breakdown> {
        routing::cpu(self, package)
    }
}

fn planned(runtime: &Runtime, plan: RoutePlan) -> Result<SessionBuilder, Breakdown> {
    let builder = ort::session::Session::builder(&runtime.environment).map_err(fault)?;
    let builder = builder.with_optimization_level(plan.optimisation).map_err(fault)?;
    if plan.threads { builder.with_intra_threads(runtime.threads).map_err(fault) } else { Ok(builder) }
}

fn listed(plan: RoutePlan) -> Vec<ExecutionProviderDispatch> {
    let dispatch = |provider: &Provider| match provider {
        Provider::TensorRt => TensorRT::default().build().error_on_failure(),
        Provider::Cuda => CUDA::default().build().error_on_failure(),
        Provider::Cpu => CPU::default().build().error_on_failure(),
    };
    plan.providers.iter().map(dispatch).collect()
}

fn session_builder(runtime: &Runtime, plan: RoutePlan, shaping: Shaping<'_>) -> Result<SessionBuilder, Breakdown> {
    let builder = planned(runtime, plan)?;
    let builder = match shaping.record {
        Some(folder) => recording(builder, &folder.join(CONTEXT_FILE))?,
        None => builder,
    };
    install(runtime, builder, plan, shaping)
}

pub(crate) const fn largest(formula: &Formula) -> Rung {
    Rung { rows: formula.most_rows(), tokens: formula.longest_row() }
}

pub(crate) const fn prepared_rows(formula: &Formula) -> PreparedRows {
    PreparedRows::of(formula.kind, largest(formula))
}

fn install(
    runtime: &Runtime,
    builder: SessionBuilder,
    plan: RoutePlan,
    shaping: Shaping<'_>,
) -> Result<SessionBuilder, Breakdown> {
    let builder = match shaping.kernels {
        Some(kernels) => runtime.attached(builder, kernels, &GraphTaken::Between(ranged(shaping.profile)))?,
        None => builder,
    };
    builder.with_execution_providers(listed(plan)).map_err(fault)
}

pub(crate) fn exact(formula: &Formula, rows: u32) -> Bounds {
    let lengths = RowLengths::every(formula.longest_row());
    Bounds {
        lengths,
        fewest: at(fewest_tokens(formula.longest_row())),
        known: formula.vocabulary,
        rows: at(rows),
        filled: None,
    }
}

pub(crate) fn filled(formula: &Formula, calls: &FullCalls) -> Bounds {
    let CallsFilled { lengths, fewest, rows, filling } = CallsFilled::of(calls, formula.longest_row());
    Bounds { lengths, fewest, known: formula.vocabulary, rows, filled: Some(filling) }
}

struct Produced {
    width: usize,
    values: Vec<f32>,
}

pub struct Session {
    inner: PartSession,
    output: String,
    route: ModelRoute,
    bounds: Bounds,
}

impl Session {
    #[must_use]
    pub const fn route(&self) -> ModelRoute {
        self.route
    }

    #[must_use]
    pub const fn limits(&self) -> Bounds {
        self.bounds
    }

    pub fn embed(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        let vectors = self.answers(rows)?;
        if meaningless(&vectors) { Err(unsound(&vectors)) } else { Ok(vectors) }
    }

    pub(crate) fn answers(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        self.admit(rows)?;
        let mut vectors = Vec::with_capacity(rows.len());
        for part in self.bounds.parts(rows) {
            let Produced { width, values } = self.run(part, self.bounds)?;
            vectors.extend(values.chunks_exact(width).map(<[f32]>::to_vec));
        }
        Ok(vectors)
    }

    pub fn make_ready(&mut self, told: &dyn Fn()) -> Result<(), Breakdown> {
        for shape in self.bounds.shapes() {
            told();
            self.meet(shape)?;
        }
        Ok(())
    }

    pub fn meet(&mut self, shape: RowsShape) -> Result<(), Breakdown> {
        let RowsShape { rows, tokens } = shape;
        self.run(&vec![vec![0; tokens]; rows], self.bounds).map(|_| ())
    }

    pub fn score(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        let scores = self.scores(rows)?;
        if finite(&scores) { Ok(scores) } else { Err(Breakdown::Number) }
    }

    pub(crate) fn scores(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        ranking::ranked(self, &mut [], rows)
    }

    fn admit(&self, rows: &[Vec<u32>]) -> Result<(), Breakdown> {
        let most = self.bounds.rows;
        require_sound(rows, self.bounds)?;
        let crowded = self.bounds.filled.is_none() && rows.len() > most;
        if crowded { Err(Breakdown::Crowd { rows: rows.len(), most }) } else { Ok(()) }
    }

    fn run(&mut self, rows: &[Vec<u32>], bounds: Bounds) -> Result<Produced, Breakdown> {
        let padding = padded(rows, bounds)?;
        let sent = [padding.rows, padding.tokens];
        let ids = TensorRef::from_array_view((sent, padding.ids.as_slice())).map_err(fault)?;
        let mask = TensorRef::from_array_view((sent, padding.mask.as_slice())).map_err(fault)?;
        let asked = sent.map(|side| i64::try_from(side).unwrap_or(i64::MAX)).to_vec();
        let given = ort::inputs![TOKEN_INPUT => ids, MASK_INPUT => mask];
        let outputs = self.inner.run(asked, |inner| inner.run(given).map_err(fault))?;
        let Some(vectors) = outputs.get(self.output.as_str()) else {
            return Err(Breakdown::Shape(format!("no output {}", self.output)));
        };
        let (shape, values) = vectors.try_extract_tensor::<f32>().map_err(fault)?;
        let width = match shape.get(1).copied().map(usize::try_from) {
            Some(Ok(width)) if width > 0 => width,
            _ => return Err(Breakdown::Shape(format!("{shape:?}"))),
        };
        let Some(kept) = padding.kept(width, values) else {
            return Err(Breakdown::Shape(format!("{shape:?}")));
        };
        Ok(Produced { width, values: kept.to_vec() })
    }
}
