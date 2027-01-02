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
use sift_model::unfit::Unfit;
use sift_sched::pool::Lost;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::profile::{Compiler, Profile, fewest_tokens, profile, usual_area};
use crate::rounding::Shapes;
use crate::session::levels::levels;
use crate::session::opening::{PartSession, PreparedParts, ROWS_PART};
use crate::session::padding::{Bounds, padded, require_sound};
use crate::session::plugged::{MadeOnce, Plugged};
use crate::session::provider::{GraphTaken, ShapeRange, attached, recording};
use crate::session::seating::SeatFault;
use crate::session::shapes_met::AsideTold;
use crate::session::vectors::finite;

pub mod padding;
mod levels;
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
mod bare;
mod routing;
mod verify;

pub(crate) use bare::bare;
pub use providers::check_provider;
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
    shapes: Shapes,
    tuned: Compiler,
    rows: Option<u32>,
}

const TENSORRT_PLAN: RoutePlan = RoutePlan {
    route: ModelRoute::TensorRt,
    providers: &[Provider::TensorRt, Provider::Cuda],
    optimisation: GraphOptimizationLevel::Disable,
    threads: false,
    shapes: Shapes::Exact,
    tuned: Compiler::TensorRt,
    rows: None,
};

const RTX_PLAN: RoutePlan = RoutePlan {
    route: ModelRoute::Rtx,
    providers: &[],
    optimisation: GraphOptimizationLevel::Level3,
    threads: false,
    shapes: Shapes::Laddered,
    tuned: Compiler::Rtx,
    rows: None,
};

const CPU_PLAN: RoutePlan = RoutePlan {
    route: ModelRoute::Cpu,
    providers: &[Provider::Cpu],
    optimisation: GraphOptimizationLevel::Level3,
    threads: true,
    shapes: Shapes::Exact,
    tuned: Compiler::TensorRt,
    rows: None,
};

#[derive(Clone)]
pub struct Runtime {
    environment: Environment,
    library: PathBuf,
    providers: PathBuf,
    libraries: MadeOnce<ContentHash>,
    plugged: Plugged,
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
        let (libraries, plugged, told) = (MadeOnce::default(), Plugged::default(), AsideTold::default());
        let threads = DEFAULT_THREADS;
        Ok(Self { environment, library, providers, libraries, plugged, told, threads, files, clock })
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
    pub fn provided(&self, folder: &Path) -> Self {
        Self { providers: folder.to_owned(), libraries: MadeOnce::default(), ..self.clone() }
    }

    pub fn engine(&self, package: &Package, rung: &Path) -> Result<Session, Breakdown> {
        routing::engine_at(self, package, &rung.join(CONTEXT_FILE))
    }

    pub fn prepared(&self, package: &Package, parts: &PreparedParts) -> Result<Session, Breakdown> {
        routing::rtx(self, package, &parts.folder.join(ROWS_PART))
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

fn ranged(profile: Profile) -> ShapeRange {
    let Profile { smallest, optimal, largest } = profile;
    let [least, usual, most] = [smallest, optimal, largest].map(|size| size.written(TOKEN_INPUT, MASK_INPUT));
    ShapeRange { least, usual, most }
}

pub(crate) fn prepared_range(formula: &Formula) -> ShapeRange {
    ranged(profile(formula, Compiler::Rtx))
}

fn install(
    runtime: &Runtime,
    builder: SessionBuilder,
    plan: RoutePlan,
    shaping: Shaping<'_>,
) -> Result<SessionBuilder, Breakdown> {
    let builder = match shaping.kernels {
        Some(kernels) => attached(runtime, builder, kernels, &GraphTaken::Between(ranged(shaping.profile)))?,
        None => builder,
    };
    builder.with_execution_providers(listed(plan)).map_err(fault)
}

fn commit(package: &Package, plan: RoutePlan, inner: PartSession) -> Result<Session, Breakdown> {
    let mut session = built(package, plan, inner);
    verify(&mut session, package)?;
    Ok(session)
}

fn built(package: &Package, plan: RoutePlan, inner: PartSession) -> Session {
    let formula = package.formula();
    let bounds = Bounds {
        most: at(formula.longest_row()),
        fewest: at(fewest_tokens(formula)),
        known: formula.vocabulary,
        rows: at(plan.rows.unwrap_or_else(|| formula.most_rows())),
        area: usual_area(formula, plan.tuned),
        shapes: plan.shapes,
    };
    Session { inner, route: plan.route, output: formula.output.clone(), bounds }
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
    pub const fn rows(&self) -> usize {
        self.bounds.rows
    }

    pub fn embed(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        let vectors = self.answers(rows)?;
        if meaningless(&vectors) { Err(unsound(&vectors)) } else { Ok(vectors) }
    }

    pub(crate) fn answers(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        self.admit(rows)?;
        let Produced { width, values } = self.run(rows, self.bounds)?;
        Ok(values.chunks_exact(width).map(<[f32]>::to_vec).collect())
    }

    pub(crate) fn lone_lengths(&self) -> Vec<usize> {
        self.bounds.lone_lengths()
    }

    pub fn meet(&mut self, lengths: &[usize]) -> Result<(), Breakdown> {
        lengths.iter().try_for_each(|tokens| self.answers(&[vec![0; *tokens]]).map(|_| ()))
    }

    pub fn score(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        let scores = self.scores(rows)?;
        if finite(&scores) { Ok(scores) } else { Err(Breakdown::Number) }
    }

    pub(crate) fn scores(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        self.admit(rows)?;
        let mut scored: Vec<(usize, f32)> = Vec::with_capacity(rows.len());
        for (tokens, level) in levels(rows, self.bounds.most) {
            let Produced { width, values } = self.run(&level.rows, Bounds { fewest: tokens, ..self.bounds })?;
            if width != 1 {
                let found = format!("one score a row needs width 1, the graph answers {width}");
                return Err(Breakdown::Shape(found));
            }
            scored.extend(level.places.into_iter().zip(values));
        }
        scored.sort_by_key(|(place, _)| *place);
        Ok(scored.into_iter().map(|(_, score)| score).collect())
    }

    fn admit(&self, rows: &[Vec<u32>]) -> Result<(), Breakdown> {
        let most = self.bounds.rows;
        require_sound(rows, self.bounds)?;
        if rows.len() > most { Err(Breakdown::Crowd { rows: rows.len(), most }) } else { Ok(()) }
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
