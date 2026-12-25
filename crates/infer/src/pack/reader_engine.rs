use std::ffi::OsString;
use std::path::{Path, PathBuf};

use sift_core::time::{Clock, Deadline};
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::reading_package::{ReaderPieces, ReadingPackage};
use sift_model::reading_recipe::ReadingRecipe;
use sift_model::rung::ENGINE_RECORD;
use sift_store::files::Files;

use crate::pack::engine::{
    BUILDER_LEVEL, BUILDING_FOLDER, BuilderRun, BuiltEngine, DeviceReport, ENGINE_CONTEXT_FILE, ENGINE_FILE,
    ENGINES_FOLDER, EngineWanted, PartAsked, build_part, folder_name,
};
use crate::pack::place::PackingPlace;
use crate::pack::reading::reseat::{fold_signals, seat_signals};
use crate::pack::reading::sight::sight_signals;
use crate::pack::reading::{GraphSignals, ReaderDims, decoder_signals, stack_signals};
use crate::pack::{BuilderFault, PackFault};
use crate::reader_engines::{ENGINE_PARTS, EnginePart, READING_RUNGS, ReaderBoxes, reading_rows};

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

fn signals_of(part: EnginePart, recipe: &ReadingRecipe) -> GraphSignals {
    let side = |value: u32| usize::try_from(value).unwrap_or(usize::MAX);
    let dims = ReaderDims {
        layers: side(recipe.layers),
        hidden: side(recipe.hidden),
        kv_heads: side(recipe.kv_heads),
        head_dim: side(recipe.head_dim),
    };
    match part {
        EnginePart::Sight => sight_signals(side(recipe.patch), side(recipe.hidden)),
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
    package: &'a ReadingPackage,
    temporary: &'a Path,
    boxes: ReaderBoxes,
}

impl ReaderEngines<'_> {
    fn part(&self, part: EnginePart) -> Result<DeviceReport, PackFault> {
        let graph = graph_of(part, &self.package.files(PackageDevice::Gpu));
        let engine = self.temporary.join(part.folder()).join(ENGINE_FILE);
        let signals = signals_of(part, self.package.recipe());
        let arguments = PartBox { part, boxes: self.boxes }.arguments(&graph, &engine, &signals.inputs);
        let asked = PartAsked { name: part.folder(), graph: &graph, signals, arguments };
        build_part(self.files, self.run, self.temporary, asked)
    }

    fn built(&self, engines: &Path) -> Result<BuiltEngine, PackFault> {
        let mut reports = ENGINE_PARTS.iter().map(|part| self.part(*part)).collect::<Result<Vec<_>, _>>()?;
        let Some(report) = reports.pop() else { return Err(BuilderFault::Missing(engines.to_owned()).into()) };
        let rung = self.boxes.rung();
        let folder = engines.join(folder_name(&report.device, &report.version)).join(rung.folder());
        let moved = ENGINE_PARTS.iter().flat_map(|part| [ENGINE_FILE, ENGINE_CONTEXT_FILE].map(|file| (part, file)));
        for (part, file) in moved {
            let made = self.temporary.join(part.folder()).join(file);
            self.files.rename(&made, &folder.join(part.folder()).join(file))?;
        }
        let noted = self.temporary.join(ENGINE_RECORD);
        self.files.write(&noted, rung.written().as_bytes())?;
        self.files.rename(&noted, &folder.join(ENGINE_RECORD))?;
        let held = folder.join(EnginePart::Step.folder());
        let (engine, context) = (held.join(ENGINE_FILE), held.join(ENGINE_CONTEXT_FILE));
        Ok(BuiltEngine { folder, engine, context, device: report.device, version: report.version })
    }
}

pub(crate) fn build_reader(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    wanted: &EngineWanted<'_>,
) -> Result<BuiltEngine, PackFault> {
    let package = ReadingPackage::open(files, wanted.package, Trust::Contents, deadline)?;
    let Some(prompt_rows) = reading_rows(wanted.rows) else {
        let offered = READING_RUNGS.iter().map(ToString::to_string).collect::<Vec<String>>().join(", ");
        return Err(BuilderFault::Rungless { asked: wanted.rows.unwrap_or(0), offered }.into());
    };
    let boxes = ReaderBoxes::of(package.recipe(), prompt_rows);
    let engines = wanted.package.join(ENGINES_FOLDER);
    let place = PackingPlace::begin(files, &engines.join(BUILDING_FOLDER))?;
    place.run(|temporary| {
        let run = BuilderRun { clock, deadline, builder: wanted.builder };
        ReaderEngines { files, run: &run, package: &package, temporary, boxes }.built(&engines)
    })
}
