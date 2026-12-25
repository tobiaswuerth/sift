use std::ffi::OsString;
use std::path::{Path, PathBuf};

use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::reading_package::{ReaderPieces, ReadingPackage};
use sift_store::files::Files;

use crate::pack::engine::{
    BUILDER_LEVEL, BUILDING_FOLDER, BuilderRun, BuiltEngine, DeviceReport, ENGINE_FILE, ENGINES_FOLDER, EngineWanted,
    PartAsked, RungMade, build_part, settle,
};
use crate::pack::place::PackingPlace;
use crate::pack::reading::reseat::{fold_signals, seat_signals};
use crate::pack::reading::sight::sight_signals;
use crate::pack::reading::tower::tower_signals;
use crate::pack::reading::{GraphSignals, ReaderDims, decoder_signals, stack_signals};
use crate::pack::{BuilderFault, PackFault};
use crate::reader_engines::{DESCRIBING_RUNGS, ENGINE_PARTS, EnginePart, READING_RUNGS, ReaderBoxes, rows_among};

const USUAL_HELD: u32 = 512;
const USUAL_PROMPT: u32 = 256;
const USUAL_PATCHES: u32 = 1024;

#[derive(Clone, Copy)]
enum Corner {
    Least,
    Usual,
    Most,
}

fn cornered(corner: Corner, sizes: [u32; 3]) -> u32 {
    let [least, usual, most] = sizes;
    match corner {
        Corner::Least => least,
        Corner::Usual => usual.min(most),
        Corner::Most => most,
    }
}

fn graph_of(part: EnginePart, pieces: &ReaderPieces) -> PathBuf {
    match part {
        EnginePart::Sight => pieces.sight.clone(),
        EnginePart::Prompt | EnginePart::Step => pieces.decoder.clone(),
        EnginePart::Fold => pieces.fold.clone(),
        EnginePart::Stack => pieces.stack.clone(),
        EnginePart::Seat => pieces.seat.clone(),
    }
}

#[derive(Clone, Copy)]
pub(crate) enum PictureSide {
    Tapped,
    Towered,
}

struct EngineModel {
    pieces: ReaderPieces,
    dims: ReaderDims,
    patch: usize,
    side: PictureSide,
}

impl EngineModel {
    fn of(pieces: ReaderPieces, sizes: [u32; 5], side: PictureSide) -> Self {
        let [layers, hidden, kv_heads, head_dim, patch] = sizes.map(|size| usize::try_from(size).unwrap_or(usize::MAX));
        Self { pieces, dims: ReaderDims { layers, hidden, kv_heads, head_dim }, patch, side }
    }
}

enum SeatedPackage {
    Reading(ReadingPackage),
    Describing(DescribingPackage),
}

impl SeatedPackage {
    fn open(job: &EngineJob<'_>, side: PictureSide) -> Result<Self, PackFault> {
        let EngineJob { files, deadline, wanted, .. } = *job;
        Ok(match side {
            PictureSide::Tapped => {
                Self::Reading(ReadingPackage::open(files, wanted.package, Trust::Contents, deadline)?)
            }
            PictureSide::Towered => {
                Self::Describing(DescribingPackage::open(files, wanted.package, Trust::Contents, deadline)?)
            }
        })
    }

    fn model(&self) -> EngineModel {
        match self {
            Self::Reading(package) => {
                let recipe = package.recipe();
                let sizes = [recipe.layers, recipe.hidden, recipe.kv_heads, recipe.head_dim, recipe.patch];
                EngineModel::of(package.files(PackageDevice::Gpu), sizes, PictureSide::Tapped)
            }
            Self::Describing(package) => {
                let recipe = package.recipe();
                let sizes = [recipe.layers, recipe.hidden, recipe.kv_heads, recipe.head_dim, recipe.patch];
                EngineModel::of(package.files(PackageDevice::Gpu), sizes, PictureSide::Towered)
            }
        }
    }

    const fn rungs(&self) -> &'static [u32] {
        match self {
            Self::Reading(_) => &READING_RUNGS,
            Self::Describing(_) => &DESCRIBING_RUNGS,
        }
    }

    fn boxes(&self, prompt_rows: u32) -> ReaderBoxes {
        match self {
            Self::Reading(package) => ReaderBoxes::of(package.recipe(), prompt_rows),
            Self::Describing(package) => ReaderBoxes::describing(package.recipe(), prompt_rows),
        }
    }
}

fn signals_of(part: EnginePart, model: &EngineModel) -> GraphSignals {
    let dims = model.dims;
    match part {
        EnginePart::Sight => match model.side {
            PictureSide::Tapped => sight_signals(model.patch, dims.hidden),
            PictureSide::Towered => tower_signals(model.patch, dims.hidden),
        },
        EnginePart::Prompt | EnginePart::Step => decoder_signals(dims, Element::Float16),
        EnginePart::Fold => fold_signals(dims, Element::Float16),
        EnginePart::Stack => stack_signals(dims, Element::Float16),
        EnginePart::Seat => seat_signals(dims, Element::Float16),
    }
}

struct PartBox {
    part: EnginePart,
    boxes: ReaderBoxes,
}

impl PartBox {
    fn rows(&self, corner: Corner) -> u32 {
        let most = match self.part {
            EnginePart::Sight => self.boxes.pictures,
            EnginePart::Prompt | EnginePart::Stack => self.boxes.prompt_rows,
            EnginePart::Step | EnginePart::Fold | EnginePart::Seat => self.boxes.rows,
        };
        cornered(corner, [1, most, most])
    }

    fn tokens(&self, corner: Corner) -> u32 {
        match self.part {
            EnginePart::Prompt | EnginePart::Stack | EnginePart::Seat => {
                cornered(corner, [1, USUAL_PROMPT, self.boxes.prompt])
            }
            EnginePart::Sight | EnginePart::Step | EnginePart::Fold => 1,
        }
    }

    fn old(&self, corner: Corner) -> u32 {
        match self.part {
            EnginePart::Step | EnginePart::Fold | EnginePart::Seat => {
                cornered(corner, [1, USUAL_HELD, self.boxes.held])
            }
            EnginePart::Sight | EnginePart::Prompt | EnginePart::Stack => 1,
        }
    }

    fn refill_side(&self, name: &str, corner: Corner) -> Option<u32> {
        let boxes = &self.boxes;
        let sizes = match name {
            "fresh" => [1, boxes.prompt_rows, boxes.rows],
            "padding_old" => [1, 1, boxes.prompt],
            "dropped" => [1, 1, boxes.held],
            "padding_fresh" => [1, self.old(corner).saturating_sub(self.tokens(corner)), boxes.held],
            _ => return None,
        };
        Some(cornered(corner, sizes))
    }

    fn side(&self, name: &str, corner: Corner) -> u32 {
        let boxes = &self.boxes;
        match name {
            "rows" => self.rows(corner),
            "gathered" => cornered(corner, [1, boxes.rows.div_euclid(2), boxes.rows]),
            "patches" => cornered(corner, [boxes.block, USUAL_PATCHES, boxes.patches]),
            "tokens" => self.tokens(corner),
            "old" => self.old(corner),
            "held" => self.old(corner).saturating_add(self.tokens(corner)),
            other => self.refill_side(other, corner).unwrap_or(boxes.room),
        }
    }

    fn shapes(&self, inputs: &[ValueInfo], corner: Corner) -> String {
        let sized = |side: &Dimension| match side {
            Dimension::Fixed(size) => size.to_string(),
            Dimension::Named(name) => self.side(name, corner).to_string(),
        };
        let written = |input: &ValueInfo| {
            let sides: Vec<String> = input.shape.iter().map(sized).collect();
            format!("{}:{}", input.name, sides.join("x"))
        };
        inputs.iter().map(written).collect::<Vec<String>>().join(",")
    }

    fn arguments(&self, graph: &Path, engine: &Path, inputs: &[ValueInfo]) -> Vec<OsString> {
        let listed = [
            format!("--onnx={}", graph.display()),
            String::from("--stronglyTyped"),
            format!("--builderOptimizationLevel={BUILDER_LEVEL}"),
            format!("--minShapes={}", self.shapes(inputs, Corner::Least)),
            format!("--optShapes={}", self.shapes(inputs, Corner::Usual)),
            format!("--maxShapes={}", self.shapes(inputs, Corner::Most)),
            format!("--saveEngine={}", engine.display()),
            String::from("--skipInference"),
        ];
        listed.into_iter().map(OsString::from).collect()
    }
}

struct ReaderEngines<'a> {
    files: &'a dyn Files,
    run: &'a BuilderRun<'a>,
    model: &'a EngineModel,
    temporary: &'a Path,
    boxes: ReaderBoxes,
}

impl ReaderEngines<'_> {
    fn part(&self, part: EnginePart) -> Result<DeviceReport, PackFault> {
        let graph = graph_of(part, &self.model.pieces);
        let engine = self.temporary.join(part.folder()).join(ENGINE_FILE);
        let signals = signals_of(part, self.model);
        let arguments = PartBox { part, boxes: self.boxes }.arguments(&graph, &engine, &signals.inputs);
        let asked = PartAsked { name: part.folder(), graph: &graph, signals, arguments };
        build_part(self.files, self.run, self.temporary, asked)
    }

    fn built(&self, engines: &Path) -> Result<BuiltEngine, PackFault> {
        let mut reports = ENGINE_PARTS.iter().map(|part| self.part(*part)).collect::<Result<Vec<_>, _>>()?;
        let Some(report) = reports.pop() else { return Err(BuilderFault::Missing(engines.to_owned()).into()) };
        let parts = ENGINE_PARTS.map(EnginePart::folder);
        let shown = EnginePart::Step.folder();
        let made = RungMade { engines, temporary: self.temporary, parts: &parts, shown, rung: self.boxes.rung() };
        settle(self.files, report, &made)
    }
}

#[derive(Clone, Copy)]
struct EngineJob<'a> {
    files: &'a dyn Files,
    clock: &'a dyn Clock,
    deadline: Deadline,
    wanted: &'a EngineWanted<'a>,
}

impl EngineJob<'_> {
    fn rows(&self, rungs: &[u32]) -> Result<u32, PackFault> {
        let offered = || rungs.iter().map(ToString::to_string).collect::<Vec<String>>().join(", ");
        let none = || BuilderFault::Rungless { asked: self.wanted.rows.unwrap_or(0), offered: offered() };
        rows_among(rungs, self.wanted.rows).ok_or_else(|| none().into())
    }

    fn build(&self, model: &EngineModel, boxes: ReaderBoxes) -> Result<BuiltEngine, PackFault> {
        let Self { files, clock, deadline, wanted } = *self;
        let engines = wanted.package.join(ENGINES_FOLDER);
        let place = PackingPlace::begin(files, &engines.join(BUILDING_FOLDER))?;
        place.run(|temporary| {
            let run = BuilderRun { clock, deadline, builder: wanted.builder };
            ReaderEngines { files, run: &run, model, temporary, boxes }.built(&engines)
        })
    }
}

pub(crate) fn build_seated(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    wanted: &EngineWanted<'_>,
    side: PictureSide,
) -> Result<BuiltEngine, PackFault> {
    let job = EngineJob { files, clock, deadline, wanted };
    let package = SeatedPackage::open(&job, side)?;
    let prompt_rows = job.rows(package.rungs())?;
    job.build(&package.model(), package.boxes(prompt_rows))
}
