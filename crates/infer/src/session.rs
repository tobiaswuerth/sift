use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ort::environment::Environment;
use ort::ep::{CPU, CUDA, ExecutionProviderDispatch, TensorRT};
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::value::TensorRef;

use sift_core::num::{at, unit};
use sift_core::time::Clock;
use sift_model::formula::{MASK_INPUT, TOKEN_INPUT};
use sift_model::libraries::ModelRoute;
use sift_model::package::Package;
use sift_model::unfit::Unfit;
use sift_sched::pool::Lost;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::files::Files;

use crate::profile::{Compiler, Profile, fewest_tokens, usual_area};
use crate::session::batches::{Produced, Rejoined, cut};
use crate::session::padding::{Bounds, Shapes, padded, require_sound};
use crate::session::plugged::Plugged;
use crate::session::seating::SeatFault;

pub mod padding;
pub mod batches;
pub mod plugged;
pub mod seating;
pub mod decoding;
pub mod reseating;
pub mod outlining;
pub mod lining;
mod scanning;
pub mod rungs;
mod bare;
mod routing;
mod vectors;
mod verify;
mod wording;

pub(crate) use bare::bare;
pub(crate) use verify::{answers, verify};

#[derive(Clone, Copy)]
pub(crate) struct Shaping<'a> {
    pub(crate) record: Option<&'a Path>,
    pub(crate) kernels: &'a Path,
    pub(crate) profile: Profile,
}

const ENVIRONMENT: &str = "sift";
const DEFAULT_THREADS: usize = 1;
const RTX_FOLDER: &str = "rtx";
const CONTEXT_FILE: &str = "context.onnx";
const RTX_PROVIDER: &str = "NvTensorRTRTXExecutionProvider";
const CACHE_OPTION: &str = "nv_runtime_cache_path";
const PROFILE_MIN: &str = "nv_profile_min_shapes";
const PROFILE_OPT: &str = "nv_profile_opt_shapes";
const PROFILE_MAX: &str = "nv_profile_max_shapes";
const CONTEXT_ENABLE: &str = "ep.context_enable";
const CONTEXT_PATH: &str = "ep.context_file_path";
const CONTEXT_EMBED: &str = "ep.context_embed_mode";
const CONTEXT_ON: &str = "1";
const CONTEXT_EXTERNAL: &str = "0";

const RTX_PLUGIN: &str = if cfg!(windows) {
    "onnxruntime_providers_nv_tensorrt_rtx.dll"
} else {
    "libonnxruntime_providers_nv_tensorrt_rtx.so"
};
const TENSORRT_PROVIDER: &str =
    if cfg!(windows) { "onnxruntime_providers_tensorrt.dll" } else { "libonnxruntime_providers_tensorrt.so" };
const NOT_THERE: &str = "it is not there: `sift setup` brings the libraries of a route";

#[derive(Debug)]
pub struct EngineRefusal {
    pub path: PathBuf,
    pub failure: Breakdown,
}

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
    Engines { folder: PathBuf, refused: Vec<EngineRefusal> },
    Unrecorded(Unfit),
    Unranked,
    Unembedded,
}

impl std::error::Error for Breakdown {}

impl Breakdown {
    #[must_use]
    pub const fn harmless(&self) -> bool {
        let asked = matches!(self, Self::Empty | Self::Long { .. } | Self::Unknown { .. } | Self::Picture { .. });
        asked || matches!(self, Self::Unranked | Self::Unembedded)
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
    plugin: PathBuf,
    plugged: Plugged,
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
        let plugin = library.with_file_name(RTX_PLUGIN);
        Ok(Self { environment, plugin, plugged: Plugged::default(), threads: DEFAULT_THREADS, files, clock })
    }

    #[must_use]
    pub fn staffed(&self, threads: usize) -> Self {
        let mut staffed = self.clone();
        staffed.threads = threads;
        staffed
    }

    #[must_use]
    pub fn provided(&self, folder: &Path) -> Self {
        Self { plugin: folder.join(RTX_PLUGIN), ..self.clone() }
    }

    pub fn session(&self, package: &Package, route: ModelRoute) -> Result<Session, Breakdown> {
        match route {
            ModelRoute::TensorRt => routing::tensorrt(self, package),
            ModelRoute::Rtx => routing::rtx(self, package),
            ModelRoute::Cpu => routing::cpu(self, package),
        }
    }
}

pub fn check_provider(route: ModelRoute, folder: &Path) -> Result<(), Breakdown> {
    let provider = match route {
        ModelRoute::TensorRt => TENSORRT_PROVIDER,
        ModelRoute::Rtx => RTX_PLUGIN,
        ModelRoute::Cpu => return Ok(()),
    };
    let path = folder.join(provider);
    if path.is_file() { Ok(()) } else { Err(Breakdown::Library { path, cause: NOT_THERE.to_owned() }) }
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

fn install(
    runtime: &Runtime,
    builder: SessionBuilder,
    plan: RoutePlan,
    shaping: Shaping<'_>,
) -> Result<SessionBuilder, Breakdown> {
    let plugged = matches!(plan.route, ModelRoute::Rtx);
    let builder = if plugged { attach_rtx(runtime, builder, shaping)? } else { builder };
    builder.with_execution_providers(listed(plan)).map_err(fault)
}

fn attach_rtx(runtime: &Runtime, builder: SessionBuilder, shaping: Shaping<'_>) -> Result<SessionBuilder, Breakdown> {
    let Runtime { environment, plugin, plugged, .. } = runtime;
    let mut options = Vec::new();
    options.push((format!("{RTX_PROVIDER}.{CACHE_OPTION}"), shaping.kernels.display().to_string()));
    let Profile { smallest, optimal, largest } = shaping.profile;
    options.push((format!("{RTX_PROVIDER}.{PROFILE_MIN}"), smallest.written(TOKEN_INPUT, MASK_INPUT)));
    options.push((format!("{RTX_PROVIDER}.{PROFILE_OPT}"), optimal.written(TOKEN_INPUT, MASK_INPUT)));
    options.push((format!("{RTX_PROVIDER}.{PROFILE_MAX}"), largest.written(TOKEN_INPUT, MASK_INPUT)));
    let registered = plugged.once(|| environment.register_ep_library(RTX_PROVIDER, plugin).map_err(fault));
    let devices: Vec<_> =
        environment.devices().filter(|device| matches!(device.ep(), Ok(name) if name == RTX_PROVIDER)).collect();
    let absent =
        devices.is_empty().then_some(Breakdown::Runtime(format!("the provider {RTX_PROVIDER} offers no device")));
    let attached = builder.with_devices(devices, Some(options.as_slice())).map_err(fault);
    let ready = absent.map_or(attached, Err::<SessionBuilder, Breakdown>);
    registered.and(ready)
}

fn recording(builder: SessionBuilder, context: &Path) -> Result<SessionBuilder, Breakdown> {
    let builder = builder.with_config_entry(CONTEXT_ENABLE, CONTEXT_ON).map_err(fault)?;
    let builder = builder.with_config_entry(CONTEXT_PATH, context.to_string_lossy()).map_err(fault)?;
    builder.with_config_entry(CONTEXT_EMBED, CONTEXT_EXTERNAL).map_err(fault)
}

fn commit(package: &Package, plan: RoutePlan, builder: SessionBuilder, graph: &Path) -> Result<Session, Breakdown> {
    let mut session = built(package, plan, builder, graph)?;
    verify(&mut session, package)?;
    Ok(session)
}

fn built(package: &Package, plan: RoutePlan, mut builder: SessionBuilder, graph: &Path) -> Result<Session, Breakdown> {
    let inner = builder.commit_from_file(graph).map_err(fault)?;
    let formula = package.formula();
    let bounds = Bounds {
        most: at(formula.longest_row()),
        fewest: at(fewest_tokens(formula)),
        known: formula.vocabulary,
        rows: at(plan.rows.unwrap_or_else(|| formula.most_rows())),
        area: usual_area(formula, plan.tuned),
        shapes: plan.shapes,
    };
    Ok(Session { inner, route: plan.route, output: formula.output.clone(), bounds })
}

pub struct Session {
    inner: ort::session::Session,
    output: String,
    route: ModelRoute,
    bounds: Bounds,
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

pub(crate) fn meaningless(vectors: &[Vec<f32>]) -> bool {
    !vectors.is_empty() && !vectors.iter().any(|vector| unit(vector))
}

pub(crate) fn scoreless(scores: &[f32]) -> bool {
    !scores.is_empty() && !scores.iter().any(|score| score.is_finite())
}

pub(crate) fn unsound(vectors: &[Vec<f32>]) -> Breakdown {
    if vectors.iter().all(|vector| finite(vector)) { Breakdown::Length } else { Breakdown::Number }
}

impl Session {
    #[must_use]
    pub const fn route(&self) -> ModelRoute {
        self.route
    }

    #[must_use]
    pub fn batches(&self, lengths: &[usize]) -> Vec<Vec<usize>> {
        cut(lengths, self.bounds)
    }

    pub fn embed(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        let vectors = self.answers(rows)?;
        if meaningless(&vectors) { Err(unsound(&vectors)) } else { Ok(vectors) }
    }

    pub(crate) fn answers(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let Produced { width, values } = self.run(rows)?;
        Ok(values.chunks_exact(width).map(<[f32]>::to_vec).collect())
    }

    pub fn score(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        let scores = self.scores(rows)?;
        if finite(&scores) { Ok(scores) } else { Err(Breakdown::Number) }
    }

    pub(crate) fn scores(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let produced = self.run(rows)?;
        if produced.width != 1 {
            let found = format!("one score a row needs width 1, the graph answers {}", produced.width);
            return Err(Breakdown::Shape(found));
        }
        Ok(produced.values)
    }

    fn run(&mut self, rows: &[Vec<u32>]) -> Result<Produced, Breakdown> {
        require_sound(rows, self.bounds)?;
        let lengths: Vec<usize> = rows.iter().map(Vec::len).collect();
        let mut rejoined = Rejoined::of(rows.len());
        for batch in cut(&lengths, self.bounds) {
            let picked: Vec<Vec<u32>> = batch.iter().filter_map(|at| rows.get(*at).cloned()).collect();
            let Produced { width, values } = self.run_batch(&picked)?;
            rejoined.place(&batch, width, &values)?;
        }
        rejoined.whole()
    }

    fn run_batch(&mut self, rows: &[Vec<u32>]) -> Result<Produced, Breakdown> {
        let padding = padded(rows, self.bounds)?;
        let sent = [padding.rows, padding.tokens];
        let ids = TensorRef::from_array_view((sent, padding.ids.as_slice())).map_err(fault)?;
        let mask = TensorRef::from_array_view((sent, padding.mask.as_slice())).map_err(fault)?;
        let outputs = self.inner.run(ort::inputs![TOKEN_INPUT => ids, MASK_INPUT => mask]).map_err(fault)?;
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
