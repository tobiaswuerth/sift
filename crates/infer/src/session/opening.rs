use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ort::memory::{AllocationDevice, AllocatorType, MemoryInfo, MemoryType};
use ort::session::builder::SessionBuilder;
use ort::session::{Session as Inner, SessionInputValue};
use sift_core::hash::ContentHash;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;

use crate::session::provider::{GraphTaken, ShapeRange, attached, recording};
use crate::session::shapes_met::ShapesMet;
use crate::session::{
    Breakdown, CONTEXT_FILE, CPU_PLAN, RTX_PLAN, RoutePlan, Runtime, TENSORRT_PLAN, fault, listed, planned,
};

pub const ROWS_PART: &str = "rows";
const ONE_THREAD: usize = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedParts {
    pub folder: PathBuf,
    pub parts: BTreeMap<&'static str, GraphTaken>,
}

impl PreparedParts {
    #[must_use]
    pub fn shapes(&self) -> ContentHash {
        let shaped = |(part, taken): (&&str, &GraphTaken)| match taken {
            GraphTaken::Between(ShapeRange { least, usual, most }) => format!("{part}\n{least}\n{usual}\n{most}\n"),
            GraphTaken::Singly { side, left } => format!("{part}\n{side} 1\nwithout {left}\n"),
        };
        ContentHash::of(self.parts.iter().map(shaped).collect::<String>().as_bytes())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderRoute<'a> {
    Processor,
    Engine,
    Prepared(&'a PreparedParts),
}

#[derive(Clone, Copy)]
pub(super) struct PartGraph<'a> {
    pub(super) part: &'static str,
    pub(super) graph: &'a Path,
}

pub(super) struct PartSession {
    inner: Inner,
    met: ShapesMet,
}

pub(super) fn sides(values: &[SessionInputValue<'_>]) -> Vec<i64> {
    values.iter().filter_map(|value| value.dtype().tensor_shape()).flat_map(|shape| shape.to_vec()).collect()
}

impl PartSession {
    pub(super) fn open(runtime: &Runtime, mut builder: SessionBuilder, graph: &Path) -> Result<Self, Breakdown> {
        let inner = builder.commit_from_file(graph).map_err(fault)?;
        Ok(Self { inner, met: ShapesMet::new(runtime.told.clone()) })
    }

    pub(super) fn run<'s, T>(
        &'s mut self,
        shape: Vec<i64>,
        call: impl FnOnce(&'s mut Inner) -> Result<T, Breakdown>,
    ) -> Result<T, Breakdown> {
        let Self { inner, met } = self;
        met.run(shape, || call(inner))
    }
}

struct PartOpening {
    builder: SessionBuilder,
    graph: PathBuf,
}

fn routed(runtime: &Runtime, plan: RoutePlan, asked: PartGraph<'_>) -> Result<PartOpening, Breakdown> {
    let builder = planned(runtime, plan)?.with_execution_providers(listed(plan)).map_err(fault)?;
    Ok(PartOpening { builder, graph: asked.graph.to_owned() })
}

pub(super) fn named(graph: &Path, failure: Breakdown) -> Breakdown {
    let Breakdown::Runtime(cause) = failure else { return failure };
    Breakdown::Runtime(format!("{}: {cause}", graph.display()))
}

pub(super) fn lies(runtime: &Runtime, file: &Path) -> Result<bool, Breakdown> {
    match runtime.files.length(file) {
        Err(Failure::Missing(_)) => Ok(false),
        found => found.map(|_| true).map_err(|failure| Breakdown::Unrecorded(Unfit::Unreadable(failure))),
    }
}

fn prepared(runtime: &Runtime, parts: &PreparedParts, asked: PartGraph<'_>) -> Result<PartOpening, Breakdown> {
    let PartGraph { part, graph } = asked;
    let unknown = || Breakdown::Runtime(format!("the provider was told no shapes for the part `{part}`"));
    let taken = parts.parts.get(part).ok_or_else(unknown)?;
    let folder = parts.folder.join(part);
    let context = folder.join(CONTEXT_FILE);
    let builder = planned(runtime, RTX_PLAN)?.with_intra_threads(ONE_THREAD).map_err(fault)?;
    let builder = builder.with_intra_op_spinning(false).map_err(fault)?;
    let PartOpening { builder, graph } = if lies(runtime, &context)? {
        PartOpening { builder, graph: context }
    } else {
        PartOpening { builder: recording(builder, &context)?, graph: graph.to_owned() }
    };
    let attached = attached(runtime, builder, &folder, taken).map_err(|failure| named(&graph, failure));
    attached.map(|attached| PartOpening { builder: attached, graph })
}

pub(super) fn opened(
    runtime: &Runtime,
    asked: PartGraph<'_>,
    route: ReaderRoute<'_>,
) -> Result<PartSession, Breakdown> {
    let PartOpening { builder, graph } = match route {
        ReaderRoute::Processor => routed(runtime, CPU_PLAN, asked),
        ReaderRoute::Engine => routed(runtime, TENSORRT_PLAN, asked),
        ReaderRoute::Prepared(parts) => prepared(runtime, parts, asked),
    }?;
    PartSession::open(runtime, builder, &graph)
}

pub(super) fn memory(route: ReaderRoute<'_>) -> Result<MemoryInfo<'static>, Breakdown> {
    let device = match route {
        ReaderRoute::Processor => AllocationDevice::CPU,
        ReaderRoute::Engine | ReaderRoute::Prepared(_) => AllocationDevice::CUDA,
    };
    MemoryInfo::new(device, 0, AllocatorType::Device, MemoryType::Default).map_err(fault)
}
