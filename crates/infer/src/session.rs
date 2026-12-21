use std::fmt;
use std::path::{Path, PathBuf};

use ort::environment::Environment;
use ort::ep::{CPU, CUDA, TensorRT};
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::value::TensorRef;

use sift_core::num::at;
use sift_model::package::Package;

use crate::session::padding::padded;

mod bare;
mod padding;
mod scanning;
mod routing;
mod vectors;
mod verify;
mod wording;

pub(crate) use bare::bare;

#[derive(Clone, Copy)]
pub(crate) struct Shaping<'a> {
    pub(crate) threads: usize,
    pub(crate) cache: Option<&'a Path>,
    pub(crate) most_tokens: u32,
    pub(crate) most_rows: u32,
}

const ENVIRONMENT: &str = "sift";
const TOKEN_INPUT: &str = "input_ids";
const MASK_INPUT: &str = "attention_mask";
const DEFAULT_THREADS: usize = 1;
const RTX_FOLDER: &str = "rtx";
const CONTEXT_FILE: &str = "context.onnx";
const RTX_PROVIDER: &str = "NvTensorRTRTXExecutionProvider";
const CACHE_OPTION: &str = "nv_runtime_cache_path";
const PROFILE_MIN: &str = "nv_profile_min_shapes";
const PROFILE_OPT: &str = "nv_profile_opt_shapes";
const PROFILE_MAX: &str = "nv_profile_max_shapes";
const RTX_SMALLEST_TOKENS: u32 = 8;
const RTX_OPTIMAL_TOKENS: u32 = 256;
const CONTEXT_ENABLE: &str = "ep.context_enable";
const CONTEXT_PATH: &str = "ep.context_file_path";
const CONTEXT_EMBED: &str = "ep.context_embed_mode";
const CONTEXT_ON: &str = "1";
const CONTEXT_EXTERNAL: &str = "0";

#[cfg(windows)]
const fn rtx_plugin() -> &'static str {
    "onnxruntime_providers_nv_tensorrt_rtx.dll"
}

#[cfg(not(windows))]
const fn rtx_plugin() -> &'static str {
    "onnxruntime_providers_nv_tensorrt_rtx.so"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Auto,
    Gpu,
    Cpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Course {
    Context,
    Rtx,
    Cpu,
}

impl Course {
    fn allowed(self, device: Choice) -> bool {
        match device {
            Choice::Auto => true,
            Choice::Cpu => self == Self::Cpu,
            Choice::Gpu => self != Self::Cpu,
        }
    }
}

#[derive(Debug)]
pub struct Rejection {
    pub course: Course,
    pub failure: Breakdown,
}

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
    Number,
    Long { tokens: usize, most: usize },
    Engines { folder: PathBuf, refused: Vec<EngineRefusal> },
    Unavailable(Vec<Rejection>),
    Unranked,
}

impl std::error::Error for Breakdown {}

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
    Rtx,
    Cpu,
}

#[derive(Clone, Copy)]
struct RoutePlan {
    course: Course,
    providers: &'static [Provider],
    optimisation: GraphOptimizationLevel,
    threads: bool,
}

const ROUTE_PLANS: [RoutePlan; 3] = [
    RoutePlan {
        course: Course::Context,
        providers: &[Provider::TensorRt, Provider::Cuda],
        optimisation: GraphOptimizationLevel::Disable,
        threads: false,
    },
    RoutePlan {
        course: Course::Rtx,
        providers: &[Provider::Rtx],
        optimisation: GraphOptimizationLevel::Level3,
        threads: false,
    },
    CPU_PLAN,
];

const CPU_PLAN: RoutePlan = RoutePlan {
    course: Course::Cpu,
    providers: &[Provider::Cpu],
    optimisation: GraphOptimizationLevel::Level3,
    threads: true,
};

pub struct Runtime {
    environment: Environment,
    library: PathBuf,
    threads: usize,
}

impl Runtime {
    pub fn open(library: &Path) -> Result<Self, Breakdown> {
        let refused = |cause: String| Breakdown::Library { path: library.to_owned(), cause };
        let builder = ort::init_from(library).map_err(|error| refused(error.to_string()))?;
        let environment = builder.with_name(ENVIRONMENT).build().map_err(fault)?;
        Ok(Self { environment, library: library.to_owned(), threads: DEFAULT_THREADS })
    }

    #[must_use]
    pub fn staffed(&self, threads: usize) -> Self {
        Self { environment: self.environment.clone(), library: self.library.clone(), threads }
    }

    pub fn session(&self, package: &Package, device: Choice) -> Result<Session, Breakdown> {
        let mut rejected = Vec::new();
        for plan in ROUTE_PLANS.iter().copied().filter(|plan| plan.course.allowed(device)) {
            match routing::attempt(self, package, plan) {
                Ok(session) => return Ok(session),
                Err(failure) => rejected.push(Rejection { course: plan.course, failure }),
            }
        }
        Err(Breakdown::Unavailable(rejected))
    }
}

fn session_builder(
    environment: &Environment,
    library: &Path,
    plan: RoutePlan,
    shaping: Shaping<'_>,
) -> Result<SessionBuilder, Breakdown> {
    let builder = ort::session::Session::builder(environment).map_err(fault)?;
    let builder = builder.with_optimization_level(plan.optimisation).map_err(fault)?;
    let builder = if plan.threads { builder.with_intra_threads(shaping.threads).map_err(fault)? } else { builder };
    let builder = match shaping.cache {
        Some(folder) => recording(builder, &folder.join(CONTEXT_FILE))?,
        None => builder,
    };
    install(environment, builder, plan, library, shaping)
}

fn install(
    environment: &Environment,
    mut builder: SessionBuilder,
    plan: RoutePlan,
    library: &Path,
    shaping: Shaping<'_>,
) -> Result<SessionBuilder, Breakdown> {
    let mut dispatched = Vec::new();
    for provider in plan.providers {
        match provider {
            Provider::TensorRt => dispatched.push(TensorRT::default().build().error_on_failure()),
            Provider::Cuda => dispatched.push(CUDA::default().build().error_on_failure()),
            Provider::Cpu => dispatched.push(CPU::default().build().error_on_failure()),
            Provider::Rtx => builder = attach_rtx(environment, builder, library, shaping)?,
        }
    }
    builder.with_execution_providers(dispatched).map_err(fault)
}

fn rtx_shapes(rows: u32, tokens: u32) -> String {
    format!("{TOKEN_INPUT}:{rows}x{tokens},{MASK_INPUT}:{rows}x{tokens}")
}

fn attach_rtx(
    environment: &Environment,
    builder: SessionBuilder,
    library: &Path,
    shaping: Shaping<'_>,
) -> Result<SessionBuilder, Breakdown> {
    let plugin = library.with_file_name(rtx_plugin());
    let mut options = Vec::new();
    if let Some(folder) = shaping.cache {
        options.push((format!("{RTX_PROVIDER}.{CACHE_OPTION}"), folder.display().to_string()));
    }
    let smallest = shaping.most_tokens.min(RTX_SMALLEST_TOKENS);
    let optimal = shaping.most_tokens.min(RTX_OPTIMAL_TOKENS).max(smallest);
    options.push((format!("{RTX_PROVIDER}.{PROFILE_MIN}"), rtx_shapes(1, smallest)));
    options.push((format!("{RTX_PROVIDER}.{PROFILE_OPT}"), rtx_shapes(shaping.most_rows, optimal)));
    options.push((format!("{RTX_PROVIDER}.{PROFILE_MAX}"), rtx_shapes(shaping.most_rows, shaping.most_tokens)));
    let registered = environment.register_ep_library(RTX_PROVIDER, &plugin).map_err(fault);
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
    verify::verify(&mut session, package)?;
    Ok(session)
}

fn built(package: &Package, plan: RoutePlan, mut builder: SessionBuilder, graph: &Path) -> Result<Session, Breakdown> {
    let inner = builder.commit_from_file(graph).map_err(fault)?;
    Ok(Session {
        inner,
        course: plan.course,
        output: package.formula().output.clone(),
        most: at(package.formula().most_tokens),
    })
}

pub struct Session {
    inner: ort::session::Session,
    output: String,
    course: Course,
    most: usize,
}

struct Produced {
    width: usize,
    values: Vec<f32>,
}

impl Session {
    #[must_use]
    pub const fn course(&self) -> Course {
        self.course
    }

    pub fn embed(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let produced = self.run(rows)?;
        Ok(produced.values.chunks_exact(produced.width).map(<[f32]>::to_vec).collect())
    }

    pub fn score(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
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
        let padding = padded(rows, self.most)?;
        let ids = TensorRef::from_array_view((padding.shape, padding.ids.as_slice())).map_err(fault)?;
        let mask = TensorRef::from_array_view((padding.shape, padding.mask.as_slice())).map_err(fault)?;
        let outputs = self.inner.run(ort::inputs![TOKEN_INPUT => ids, MASK_INPUT => mask]).map_err(fault)?;
        let Some(vectors) = outputs.get(self.output.as_str()) else {
            return Err(Breakdown::Shape(format!("no output {}", self.output)));
        };
        let (shape, values) = vectors.try_extract_tensor::<f32>().map_err(fault)?;
        let width = match shape.get(1).copied().map(usize::try_from) {
            Some(Ok(width)) if width > 0 => width,
            _ => return Err(Breakdown::Shape(format!("{shape:?}"))),
        };
        if rows.len().checked_mul(width) != Some(values.len()) {
            return Err(Breakdown::Shape(format!("{shape:?}")));
        }
        Ok(Produced { width, values: values.to_vec() })
    }
}
