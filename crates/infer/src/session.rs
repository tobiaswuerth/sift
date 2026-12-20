use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ort::environment::Environment;
use ort::ep::{CPU, CUDA, ExecutionProviderDispatch, TensorRT};
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::value::TensorRef;

use sift_core::held::locked;
use sift_core::num::at;
use sift_model::package::{Device as PackageDevice, Package};

use crate::session::padding::padded;
use crate::session::scanning::{contexts, engines_folder};
use crate::session::vectors::cosine;

mod bare;
mod padding;
mod scanning;
mod vectors;
mod wording;

pub(crate) use bare::bare;

const ENVIRONMENT: &str = "sift";
const TOKEN_INPUT: &str = "input_ids";
const MASK_INPUT: &str = "attention_mask";
const DEFAULT_THREADS: usize = 1;
const RTX_FOLDER: &str = "rtx";
const CONTEXT_FILE: &str = "context.onnx";
const RTX_PROVIDER: &str = "NvTensorRTRTXExecutionProvider";
const CACHE_OPTION: &str = "nv_runtime_cache_path";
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
}

impl std::error::Error for Breakdown {}

fn failed(error: &impl fmt::Display) -> Breakdown {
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
    RoutePlan {
        course: Course::Cpu,
        providers: &[Provider::Cpu],
        optimisation: GraphOptimizationLevel::Level3,
        threads: true,
    },
];

pub struct Runtime {
    environment: Environment,
    library: PathBuf,
    threads: usize,
}

struct HeldRuntime {
    library: PathBuf,
    environment: Environment,
}

static HELD_RUNTIME: Mutex<Option<HeldRuntime>> = Mutex::new(None);

impl Runtime {
    pub fn open(library: &Path) -> Result<Self, Breakdown> {
        let mut held = locked(&HELD_RUNTIME);
        if let Some(open) = held.as_ref() {
            if open.library != library {
                let placed = format!("a runtime library was already loaded from {}", open.library.display());
                return Err(Breakdown::Library { path: library.to_owned(), cause: placed });
            }
            let environment = open.environment.clone();
            return Ok(Self { environment, library: open.library.clone(), threads: DEFAULT_THREADS });
        }
        let refused = |cause: String| Breakdown::Library { path: library.to_owned(), cause };
        let builder = ort::init_from(library).map_err(|error| refused(error.to_string()))?;
        let environment = builder.with_name(ENVIRONMENT).build().map_err(|error| failed(&error))?;
        let kept = environment.clone();
        *held = Some(HeldRuntime { library: library.to_owned(), environment });
        Ok(Self { environment: kept, library: library.to_owned(), threads: DEFAULT_THREADS })
    }

    #[must_use]
    pub const fn staffed(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    pub fn session(&self, package: &Package, device: Choice) -> Result<Session, Breakdown> {
        let mut rejected = Vec::new();
        for plan in ROUTE_PLANS.iter().copied().filter(|plan| plan.course.allowed(device)) {
            match self.attempt(package, plan) {
                Ok(session) => return Ok(session),
                Err(failure) => rejected.push(Rejection { course: plan.course, failure }),
            }
        }
        Err(Breakdown::Unavailable(rejected))
    }

    fn attempt(&self, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
        match plan.course {
            Course::Context => self.context(package, plan),
            Course::Rtx => self.rtx(package, plan),
            Course::Cpu => self.cpu(package, plan),
        }
    }

    fn context(&self, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
        let folder = engines_folder(package);
        let found = contexts(&folder)?;
        if found.is_empty() {
            return Err(Breakdown::Engines { folder, refused: Vec::new() });
        }
        let mut refused = Vec::new();
        for graph in found {
            match self.open_on(package, plan, &graph, None) {
                Ok(session) => return Ok(session),
                Err(failure) => refused.push(EngineRefusal { path: graph, failure }),
            }
        }
        Err(Breakdown::Engines { folder, refused })
    }

    fn rtx(&self, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
        let folder = engines_folder(package).join(RTX_FOLDER);
        let context = folder.join(CONTEXT_FILE);
        if context.is_file() {
            return self.open_on(package, plan, &context, None);
        }
        let graph = package.files(PackageDevice::Gpu).graph;
        self.open_on(package, plan, &graph, Some(&folder))
    }

    fn cpu(&self, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
        let graph = package.files(PackageDevice::Cpu).graph;
        self.open_on(package, plan, &graph, None)
    }

    fn open_on(
        &self,
        package: &Package,
        plan: RoutePlan,
        graph: &Path,
        cache: Option<&Path>,
    ) -> Result<Session, Breakdown> {
        let builder = session_builder(&self.environment, &self.library, plan, self.threads, cache)?;
        commit(package, plan, builder, graph)
    }
}

fn session_builder(
    environment: &Environment,
    library: &Path,
    plan: RoutePlan,
    workers: usize,
    cache: Option<&Path>,
) -> Result<SessionBuilder, Breakdown> {
    let builder = ort::session::Session::builder(environment).map_err(|error| failed(&error))?;
    let builder = builder.with_optimization_level(plan.optimisation).map_err(|error| failed(&error))?;
    let builder =
        if plan.threads { builder.with_intra_threads(workers).map_err(|error| failed(&error))? } else { builder };
    let builder = match cache {
        Some(folder) => recording(builder, &folder.join(CONTEXT_FILE))?,
        None => builder,
    };
    install(environment, builder, plan, library, cache)
}

fn install(
    environment: &Environment,
    mut builder: SessionBuilder,
    plan: RoutePlan,
    library: &Path,
    cache: Option<&Path>,
) -> Result<SessionBuilder, Breakdown> {
    for provider in plan.providers {
        builder = match provider {
            Provider::TensorRt => add_provider(builder, TensorRT::default().build())?,
            Provider::Cuda => add_provider(builder, CUDA::default().build())?,
            Provider::Cpu => add_provider(builder, CPU::default().build())?,
            Provider::Rtx => attach_rtx(environment, builder, library, cache)?,
        };
    }
    Ok(builder)
}

fn add_provider(builder: SessionBuilder, provider: ExecutionProviderDispatch) -> Result<SessionBuilder, Breakdown> {
    builder.with_execution_providers([provider.error_on_failure()]).map_err(|error| failed(&error))
}

fn attach_rtx(
    environment: &Environment,
    builder: SessionBuilder,
    library: &Path,
    cache: Option<&Path>,
) -> Result<SessionBuilder, Breakdown> {
    let plugin = library.with_file_name(rtx_plugin());
    let mut options = Vec::new();
    if let Some(folder) = cache {
        options.push((format!("{RTX_PROVIDER}.{CACHE_OPTION}"), folder.display().to_string()));
    }
    environment.register_ep_library(RTX_PROVIDER, &plugin).map_err(|error| failed(&error))?;
    let devices: Vec<_> =
        environment.devices().filter(|device| matches!(device.ep(), Ok(name) if name == RTX_PROVIDER)).collect();
    if devices.is_empty() {
        return Err(Breakdown::Runtime(format!("the provider {RTX_PROVIDER} offers no device")));
    }
    builder.with_devices(devices, Some(options.as_slice())).map_err(|error| failed(&error))
}

fn recording(builder: SessionBuilder, context: &Path) -> Result<SessionBuilder, Breakdown> {
    let builder = builder.with_config_entry(CONTEXT_ENABLE, CONTEXT_ON).map_err(|error| failed(&error))?;
    let builder = builder.with_config_entry(CONTEXT_PATH, context.to_string_lossy()).map_err(|error| failed(&error))?;
    builder.with_config_entry(CONTEXT_EMBED, CONTEXT_EXTERNAL).map_err(|error| failed(&error))
}

fn commit(package: &Package, plan: RoutePlan, builder: SessionBuilder, graph: &Path) -> Result<Session, Breakdown> {
    let mut session = built(package, plan, builder, graph)?;
    session.verify(package)?;
    Ok(session)
}

fn built(package: &Package, plan: RoutePlan, mut builder: SessionBuilder, graph: &Path) -> Result<Session, Breakdown> {
    let inner = builder.commit_from_file(graph).map_err(|error| failed(&error))?;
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
        let ids =
            TensorRef::from_array_view((padding.shape, padding.ids.as_slice())).map_err(|error| failed(&error))?;
        let mask =
            TensorRef::from_array_view((padding.shape, padding.mask.as_slice())).map_err(|error| failed(&error))?;
        let outputs =
            self.inner.run(ort::inputs![TOKEN_INPUT => ids, MASK_INPUT => mask]).map_err(|error| failed(&error))?;
        let Some(vectors) = outputs.get(self.output.as_str()) else {
            return Err(Breakdown::Shape(format!("no output {}", self.output)));
        };
        let (shape, values) = vectors.try_extract_tensor::<f32>().map_err(|error| failed(&error))?;
        let width = match shape.get(1).copied().map(usize::try_from) {
            Some(Ok(width)) if width > 0 => width,
            _ => return Err(Breakdown::Shape(format!("{shape:?}"))),
        };
        if rows.len().checked_mul(width) != Some(values.len()) {
            return Err(Breakdown::Shape(format!("{shape:?}")));
        }
        Ok(Produced { width, values: values.to_vec() })
    }

    fn verify(&mut self, package: &Package) -> Result<(), Breakdown> {
        let bound = package.formula().cosine;
        for case in package.reference().cases() {
            let rows = [case.ids.clone()];
            let answered = self.embed(&rows)?;
            let vector = answered.into_iter().next().unwrap_or_default();
            let found = cosine(&vector, &case.output)?;
            if !found.is_finite() || found < bound {
                return Err(Breakdown::Reference { cosine: found, bound });
            }
        }
        Ok(())
    }
}
