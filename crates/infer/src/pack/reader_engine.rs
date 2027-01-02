use std::path::{Path, PathBuf};

use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::package::Trust;
use sift_model::reading_package::{ReaderPieces, ReadingPackage};
use sift_store::files::Files;

use crate::pack::engine::{
    BUILDING_FOLDER, BuilderRun, BuiltEngine, DeviceReport, ENGINES_FOLDER, EngineWanted, PartAsked, RungMade,
    build_part, settle,
};
use crate::pack::place::PackingPlace;
use crate::pack::{BuilderFault, PackFault};
use crate::part_shapes::PictureSide;
use crate::reader_engines::{ENGINE_PARTS, EnginePart, ReaderBoxes, rows_among};
use crate::seated_package::SeatedPackage;

fn graph_of(part: EnginePart, pieces: &ReaderPieces) -> PathBuf {
    match part {
        EnginePart::Sight => pieces.sight.clone(),
        EnginePart::Prompt | EnginePart::Step => pieces.decoder.clone(),
        EnginePart::Fold => pieces.fold.clone(),
        EnginePart::Stack => pieces.stack.clone(),
        EnginePart::Seat => pieces.seat.clone(),
    }
}

struct ReaderEngines<'a> {
    files: &'a dyn Files,
    run: &'a BuilderRun<'a>,
    package: SeatedPackage<'a>,
    temporary: &'a Path,
    boxes: ReaderBoxes,
}

impl ReaderEngines<'_> {
    fn part(&self, part: EnginePart) -> Result<DeviceReport, PackFault> {
        let (graph, graphs) = (graph_of(part, &self.package.pieces()), self.package.graphs());
        let (signals, range) = (graphs.signals(part), graphs.range(part, self.boxes)?);
        let asked = PartAsked { name: part.folder(), graph: &graph, signals, range };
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

    fn build(&self, package: SeatedPackage<'_>) -> Result<BuiltEngine, PackFault> {
        let Self { files, clock, deadline, wanted } = *self;
        let boxes = package.boxes(self.rows(package.rungs())?);
        let engines = wanted.package.join(ENGINES_FOLDER);
        let place = PackingPlace::begin(files, &engines.join(BUILDING_FOLDER))?;
        place.run(|temporary| {
            let run = BuilderRun { clock, deadline, builder: wanted.builder };
            ReaderEngines { files, run: &run, package, temporary, boxes }.built(&engines)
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
    match side {
        PictureSide::Tapped => {
            let package = ReadingPackage::open(files, wanted.package, Trust::Contents, deadline)?;
            job.build(SeatedPackage::Reading(&package))
        }
        PictureSide::Towered => {
            let package = DescribingPackage::open(files, wanted.package, Trust::Contents, deadline)?;
            job.build(SeatedPackage::Describing(&package))
        }
    }
}
